//! Kısıtlama durum makinesi ve zaman modeli (ADR-0016 §3).
//!
//! Bütün aritmetik denetimlidir; hiçbir yol panik üretmez. Her belirsizlik
//! `Free` ile sonuçlanır ve nedeni [`ReleaseReason`] olarak görünür.

use crate::persist::{self, PersistedRestriction, PersistedState};
use crate::types::*;

/// Kısıtlama durumunun tek sahibi. Ekran, IPC ve depolama bu türü yalnız
/// çağırır; kuralları değiştiremez.
#[derive(Debug, Clone)]
pub struct RestrictionMachine {
    policy: RestrictionPolicy,
    state: RestrictionState,
    last_release: Option<ReleaseReason>,
}

/// Eksiksiz zaman kanıtı.
#[derive(Debug, Clone, Copy)]
struct Evidence {
    wall_ms: u64,
    mono_ms: u64,
    epoch: ClockEpoch,
    resumed: bool,
}

fn evidence(s: &TimeSample) -> Option<Evidence> {
    Some(Evidence {
        wall_ms: s.wall_ms?,
        mono_ms: s.mono_ms?,
        epoch: s.epoch?,
        resumed: s.resumed_from_suspend,
    })
}

/// Bir zaman adımının sonucu.
enum Step {
    Continue { charged_downtime_ms: u64 },
    Release(ReleaseReason),
}

fn remaining_ms(r: &Restricted, wall_ms: u64) -> u64 {
    let by_budget = r.requested_ms().saturating_sub(r.consumed_ms);
    let by_deadline = r.hard_deadline_wall_ms.saturating_sub(wall_ms);
    by_budget.min(by_deadline)
}

impl RestrictionMachine {
    pub fn new(policy: RestrictionPolicy) -> Self {
        RestrictionMachine {
            policy,
            state: RestrictionState::Free,
            last_release: None,
        }
    }

    pub fn policy(&self) -> &RestrictionPolicy {
        &self.policy
    }

    pub fn state(&self) -> &RestrictionState {
        &self.state
    }

    pub fn is_restricted(&self) -> bool {
        self.state.is_restricted()
    }

    /// Anlık görünüm. Zaman kanıtı eksikse son gözlenen duvar saati kullanılır.
    pub fn snapshot(&self, now: &TimeSample) -> RestrictionSnapshot {
        let state = match &self.state {
            RestrictionState::Free => SnapshotState::Free,
            RestrictionState::Restricted(r) => SnapshotState::Restricted {
                reason: r.reason,
                request_id: r.request_id,
                requested_secs: r.requested_secs,
                consumed_ms: r.consumed_ms,
                remaining_ms: remaining_ms(r, now.wall_ms.unwrap_or(r.last_wall_ms)),
                applied_wall_ms: r.applied_wall_ms,
                hard_deadline_wall_ms: r.hard_deadline_wall_ms,
            },
        };
        RestrictionSnapshot {
            state,
            last_release: self.last_release,
        }
    }

    /// İstenen süreyi doğrular. Dönüş: saniye.
    fn validate_duration(&self, requested: Option<i64>) -> Result<u32, RejectReason> {
        let secs = match requested {
            None => i64::from(self.policy.default_secs()),
            Some(s) => s,
        };
        if secs <= 0 {
            return Err(RejectReason::DurationNotPositive);
        }
        if secs > i64::from(self.policy.max_secs()) || secs > i64::from(MAX_DURATION_SECS) {
            return Err(RejectReason::DurationAboveMaximum);
        }
        u32::try_from(secs).map_err(|_| RejectReason::DurationOverflow)
    }

    fn rejected(&self, reason: RejectReason, request_id: u64) -> RestrictionTransition {
        RestrictionTransition {
            outcome: TransitionOutcome::ApplyRejected(reason),
            events: vec![RestrictionEvent::ApplyRejected { reason, request_id }],
            state_changed: false,
            persist: false,
        }
    }

    fn release_now(&mut self, reason: ReleaseReason) -> RestrictionTransition {
        let consumed_ms = match &self.state {
            RestrictionState::Restricted(r) => r.consumed_ms,
            RestrictionState::Free => {
                return RestrictionTransition::quiet(TransitionOutcome::NotRestricted)
            }
        };
        self.state = RestrictionState::Free;
        self.last_release = Some(reason);
        RestrictionTransition {
            outcome: TransitionOutcome::Released(reason),
            events: vec![RestrictionEvent::Released {
                reason,
                consumed_ms,
            }],
            state_changed: true,
            persist: true,
        }
    }

    /// Kısıtlama uygular.
    ///
    /// - `Free` + geçerli istek + eksiksiz zaman kanıtı → `Restricted`.
    /// - Aynı `request_id` tekrarı → değişiklik yok; süre **uzamaz**.
    /// - Sürerken başka geçerli istek → reddedilir; süren kısıtlama aynen kalır.
    /// - Sürerken geçersiz istek → fail-open (`InvalidRequest`).
    pub fn apply(&mut self, req: &ApplyRequest, now: &TimeSample) -> RestrictionTransition {
        let secs = match self.validate_duration(req.duration_secs) {
            Ok(s) => s,
            Err(reason) => {
                if self.is_restricted() {
                    let mut t = self.release_now(ReleaseReason::InvalidRequest);
                    t.events.insert(
                        0,
                        RestrictionEvent::ApplyRejected {
                            reason,
                            request_id: req.request_id,
                        },
                    );
                    return t;
                }
                return self.rejected(reason, req.request_id);
            }
        };
        if let RestrictionState::Restricted(r) = &self.state {
            return if r.request_id == req.request_id {
                RestrictionTransition::quiet(TransitionOutcome::AlreadyApplied)
            } else {
                self.rejected(RejectReason::AlreadyRestricted, req.request_id)
            };
        }
        let Some(e) = evidence(now) else {
            return self.rejected(RejectReason::TimeEvidenceMissing, req.request_id);
        };
        let Some(deadline) = u64::from(secs)
            .checked_mul(1000)
            .and_then(|ms| e.wall_ms.checked_add(ms))
        else {
            return self.rejected(RejectReason::DurationOverflow, req.request_id);
        };
        self.state = RestrictionState::Restricted(Restricted {
            reason: req.reason,
            request_id: req.request_id,
            requested_secs: secs,
            consumed_ms: 0,
            applied_wall_ms: e.wall_ms,
            hard_deadline_wall_ms: deadline,
            last_wall_ms: e.wall_ms,
            last_mono_ms: e.mono_ms,
            epoch: e.epoch,
        });
        RestrictionTransition {
            outcome: TransitionOutcome::Applied,
            events: vec![RestrictionEvent::Applied {
                reason: req.reason,
                request_id: req.request_id,
                requested_secs: secs,
                hard_deadline_wall_ms: deadline,
            }],
            state_changed: true,
            persist: true,
        }
    }

    /// Dışarıdan serbest bırakma. `Free` iken etkisizdir (`NotRestricted`).
    pub fn release(&mut self, why: ExternalRelease) -> RestrictionTransition {
        self.release_now(match why {
            ExternalRelease::Admin => ReleaseReason::AdminRelease,
            ExternalRelease::InvalidControl => ReleaseReason::InvalidRequest,
            ExternalRelease::Uninstall => ReleaseReason::Uninstall,
            ExternalRelease::StorageRecovered => ReleaseReason::StorageRecovered,
            ExternalRelease::InternalError => ReleaseReason::InternalError,
        })
    }

    /// Konsol oturumu değişti. Kısıtlama cihaz düzeyindedir: durum değişmez,
    /// yalnız olay üretilir.
    pub fn session_changed(&mut self, from: Option<u32>, to: Option<u32>) -> RestrictionTransition {
        if !self.is_restricted() {
            return RestrictionTransition::quiet(TransitionOutcome::Unchanged);
        }
        RestrictionTransition {
            outcome: TransitionOutcome::Continued,
            events: vec![RestrictionEvent::SessionChanged { from, to }],
            state_changed: false,
            persist: false,
        }
    }

    /// Kısıtlamayı bir zaman adımı ilerletir; kuralların tek uygulandığı yer.
    ///
    /// Aynı çalışma döneminde süre monoton saatle tüketilir. Dönem değiştiyse
    /// yalnız duvar saati kanıtı kalır: geri gitmişse serbest bırakılır, ileri
    /// gitmişse aradaki süre kısıtlamadan düşülür.
    fn advance(policy: &RestrictionPolicy, r: &mut Restricted, e: Evidence) -> Step {
        // İç tutarlılık: son tarih uygulandığı andan türetilir ve değişmez.
        let requested_ms = r.requested_ms();
        if r.requested_secs == 0
            || r.requested_secs > MAX_DURATION_SECS
            || r.applied_wall_ms.checked_add(requested_ms) != Some(r.hard_deadline_wall_ms)
            || r.last_wall_ms < r.applied_wall_ms
        {
            return Step::Release(ReleaseReason::InternalError);
        }
        if e.wall_ms < r.applied_wall_ms {
            return Step::Release(ReleaseReason::ClockBackwards);
        }

        let mut charged_downtime_ms = 0;
        let charge = if e.epoch == r.epoch {
            if e.mono_ms < r.last_mono_ms {
                return Step::Release(ReleaseReason::MonotonicRegressed);
            }
            let d_mono = e.mono_ms - r.last_mono_ms;
            let d_wall = i128::from(e.wall_ms) - i128::from(r.last_wall_ms);
            let skew = d_wall - i128::from(d_mono);
            let tolerance = i128::from(policy.skew_tolerance_ms());
            if e.resumed {
                // Uyku: duvar saati monotondan ileride olabilir (uyku süresi);
                // geride olamaz. Uyku süresi kısıtlamadan düşülür.
                if skew < -tolerance {
                    return Step::Release(ReleaseReason::ClockChanged);
                }
                let wall_elapsed = u64::try_from(d_wall.max(0)).unwrap_or(u64::MAX);
                d_mono.max(wall_elapsed)
            } else {
                if skew.abs() > tolerance {
                    return Step::Release(ReleaseReason::ClockChanged);
                }
                d_mono
            }
        } else {
            // Monoton saat alanı değişti: önceki değerle karşılaştırılamaz.
            if !policy.resume_across_epoch() {
                return Step::Release(ReleaseReason::EpochChanged);
            }
            if e.wall_ms < r.last_wall_ms {
                return Step::Release(ReleaseReason::ClockBackwards);
            }
            charged_downtime_ms = e.wall_ms - r.last_wall_ms;
            charged_downtime_ms
        };

        let Some(consumed) = r.consumed_ms.checked_add(charge) else {
            return Step::Release(ReleaseReason::CounterOverflow);
        };
        r.consumed_ms = consumed;
        r.last_wall_ms = e.wall_ms;
        r.last_mono_ms = e.mono_ms;
        r.epoch = e.epoch;

        if r.consumed_ms >= requested_ms {
            return Step::Release(ReleaseReason::Expired);
        }
        if e.wall_ms >= r.hard_deadline_wall_ms {
            return Step::Release(ReleaseReason::HardDeadlineReached);
        }
        Step::Continue {
            charged_downtime_ms,
        }
    }

    /// Düzenli zaman adımı. `Free` iken etkisizdir.
    pub fn tick(&mut self, now: &TimeSample) -> RestrictionTransition {
        let RestrictionState::Restricted(r) = &mut self.state else {
            return RestrictionTransition::quiet(TransitionOutcome::Unchanged);
        };
        let Some(e) = evidence(now) else {
            return self.release_now(ReleaseReason::TimeEvidenceLost);
        };
        let epoch_changed = e.epoch != r.epoch;
        match Self::advance(&self.policy, r, e) {
            Step::Release(reason) => self.release_now(reason),
            Step::Continue {
                charged_downtime_ms,
            } if epoch_changed => {
                let remaining = remaining_ms(r, e.wall_ms);
                RestrictionTransition {
                    outcome: TransitionOutcome::Continued,
                    events: vec![RestrictionEvent::Resumed {
                        epoch_changed: true,
                        charged_downtime_ms,
                        remaining_ms: remaining,
                    }],
                    state_changed: false,
                    persist: true,
                }
            }
            Step::Continue { .. } => RestrictionTransition::quiet(TransitionOutcome::Continued),
        }
    }

    /// Enjekte edilen zaman kaynağıyla [`Self::tick`].
    pub fn tick_from(&mut self, source: &dyn TimeSource) -> RestrictionTransition {
        self.tick(&source.sample())
    }

    /// Enjekte edilen zaman kaynağıyla [`Self::apply`].
    pub fn apply_from(
        &mut self,
        req: &ApplyRequest,
        source: &dyn TimeSource,
    ) -> RestrictionTransition {
        self.apply(req, &source.sample())
    }

    /// Kalıcı kayıt biçimi.
    pub fn persisted(&self) -> PersistedState {
        PersistedState::from_state(&self.state)
    }

    /// Kalıcı kaydın JSON metni.
    pub fn to_json(&self) -> String {
        self.persisted().to_json()
    }

    /// Süreç yeniden başladığında kayıtlı durumdan kurar.
    ///
    /// - `None` (kayıt yok) → `Free`.
    /// - Çözümlenemeyen, sürümü bilinmeyen veya tutarsız kayıt → `Free`
    ///   (fail-open; neden olayda görünür).
    /// - Tutarlı kısıtlama → zaman modeli [`Self::tick`] ile aynı kurallarla
    ///   uygulanır; kanıt yetmezse `Free`.
    pub fn restore(
        policy: RestrictionPolicy,
        serialized: Option<&str>,
        now: &TimeSample,
    ) -> (Self, RestrictionTransition) {
        let mut m = RestrictionMachine::new(policy);
        let fail = |m: &mut RestrictionMachine, reason: ReleaseReason, consumed_ms: u64| {
            m.last_release = Some(reason);
            RestrictionTransition {
                outcome: TransitionOutcome::Released(reason),
                events: vec![RestrictionEvent::Released {
                    reason,
                    consumed_ms,
                }],
                state_changed: false,
                persist: true,
            }
        };
        let Some(text) = serialized else {
            return (
                m,
                RestrictionTransition::quiet(TransitionOutcome::Unchanged),
            );
        };
        let record = match persist::parse(text) {
            Ok(PersistedState {
                restriction: None, ..
            }) => {
                return (
                    m,
                    RestrictionTransition::quiet(TransitionOutcome::Unchanged),
                )
            }
            Ok(PersistedState {
                restriction: Some(p),
                ..
            }) => p,
            Err(persist::ParseError::UnknownVersion) => {
                let t = fail(&mut m, ReleaseReason::UnknownStateVersion, 0);
                return (m, t);
            }
            Err(persist::ParseError::Invalid) => {
                let t = fail(&mut m, ReleaseReason::InvalidSerializedState, 0);
                return (m, t);
            }
        };
        let consumed = record.consumed_ms;
        let Some(mut r) = Self::validated(&policy, record) else {
            let t = fail(&mut m, ReleaseReason::InconsistentState, consumed);
            return (m, t);
        };
        let Some(e) = evidence(now) else {
            let t = fail(&mut m, ReleaseReason::TimeEvidenceLost, consumed);
            return (m, t);
        };
        let epoch_changed = e.epoch != r.epoch;
        match Self::advance(&policy, &mut r, e) {
            Step::Release(reason) => {
                let t = fail(&mut m, reason, r.consumed_ms);
                (m, t)
            }
            Step::Continue {
                charged_downtime_ms,
            } => {
                let remaining = remaining_ms(&r, e.wall_ms);
                m.state = RestrictionState::Restricted(r);
                let t = RestrictionTransition {
                    outcome: TransitionOutcome::Continued,
                    events: vec![RestrictionEvent::Resumed {
                        epoch_changed,
                        charged_downtime_ms,
                        remaining_ms: remaining,
                    }],
                    state_changed: false,
                    persist: true,
                };
                (m, t)
            }
        }
    }

    /// Kayıtlı kısıtlamanın kendi içinde tutarlı olduğunu doğrular.
    fn validated(policy: &RestrictionPolicy, p: PersistedRestriction) -> Option<Restricted> {
        if p.requested_secs == 0
            || p.requested_secs > policy.max_secs()
            || p.requested_secs > MAX_DURATION_SECS
        {
            return None;
        }
        let requested_ms = u64::from(p.requested_secs) * 1000;
        if p.applied_wall_ms.checked_add(requested_ms)? != p.hard_deadline_wall_ms
            || p.consumed_ms >= requested_ms
            || p.last_wall_ms < p.applied_wall_ms
            || p.last_wall_ms >= p.hard_deadline_wall_ms
        {
            return None;
        }
        Some(Restricted {
            reason: p.reason,
            request_id: p.request_id,
            requested_secs: p.requested_secs,
            consumed_ms: p.consumed_ms,
            applied_wall_ms: p.applied_wall_ms,
            hard_deadline_wall_ms: p.hard_deadline_wall_ms,
            last_wall_ms: p.last_wall_ms,
            last_mono_ms: p.last_mono_ms,
            epoch: p.epoch,
        })
    }
}
