//! Değişmezlik (invariant) testleri — özellik tabanlı testlerin bağımlılıksız
//! eşdeğeri: sabit tohumlu sözde rastgele işlem dizileri.
//!
//! Her adımdan sonra doğrulananlar:
//! - kalan süre istenen süreyi ve 1800 sn'yi aşamaz (negatif olamaz: `u64`);
//! - mutlak son tarih aynı kısıtlama boyunca **hiç değişmez** (ileri taşınamaz);
//! - tek uygulama 1800 sn'yi aşamaz ve tüketim istenen süreye ulaşınca biter;
//! - aynı çalışma döneminde kısıtlı geçen monoton süre istenen süreyi aşamaz;
//! - zaman kanıtı eksik bir adımdan veya bozuk kayıttan sonra kilit kalamaz.

use restriction::*;

/// xorshift64* — tekrarlanabilir, bağımlılıksız.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

#[derive(Clone, Copy)]
struct Clock {
    wall: u64,
    mono: u64,
    epoch: u64,
}

impl Clock {
    fn sample(&self) -> TimeSample {
        TimeSample {
            wall_ms: Some(self.wall),
            mono_ms: Some(self.mono),
            epoch: Some(ClockEpoch(self.epoch)),
            resumed_from_suspend: false,
        }
    }
}

/// Süren kısıtlamanın, uygulandığı andan beri izlenen modeli.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Tracked {
    request_id: u64,
    applied_wall_ms: u64,
    hard_deadline_wall_ms: u64,
    requested_secs: u32,
    /// Aynı çalışma döneminde, kısıtlıyken geçen monoton süre.
    mono_restricted_ms: u64,
}

fn check(m: &RestrictionMachine, now: &TimeSample, tracked: &mut Option<Tracked>, step: &str) {
    let snap = m.snapshot(now);
    match (m.state(), snap.state) {
        (RestrictionState::Free, SnapshotState::Free) => *tracked = None,
        (
            RestrictionState::Restricted(r),
            SnapshotState::Restricted {
                remaining_ms,
                requested_secs,
                consumed_ms,
                hard_deadline_wall_ms,
                applied_wall_ms,
                ..
            },
        ) => {
            assert!((1..=MAX_DURATION_SECS).contains(&requested_secs), "{step}");
            let requested_ms = u64::from(requested_secs) * 1000;
            assert!(remaining_ms <= requested_ms, "{step}: kalan > istenen");
            assert!(
                remaining_ms <= u64::from(MAX_DURATION_SECS) * 1000,
                "{step}"
            );
            assert!(
                consumed_ms < requested_ms,
                "{step}: süre dolduğu halde kısıtlı"
            );
            assert_eq!(
                hard_deadline_wall_ms,
                applied_wall_ms + requested_ms,
                "{step}: son tarih uygulamadan türemiyor"
            );
            assert_eq!(r.hard_deadline_wall_ms(), hard_deadline_wall_ms);
            let t = tracked.get_or_insert(Tracked {
                request_id: r.request_id(),
                applied_wall_ms,
                hard_deadline_wall_ms,
                requested_secs,
                mono_restricted_ms: 0,
            });
            assert_eq!(
                (
                    t.request_id,
                    t.applied_wall_ms,
                    t.hard_deadline_wall_ms,
                    t.requested_secs
                ),
                (
                    r.request_id(),
                    applied_wall_ms,
                    hard_deadline_wall_ms,
                    requested_secs
                ),
                "{step}: süren kısıtlamanın sınırları değişti"
            );
            assert!(
                consumed_ms >= t.mono_restricted_ms,
                "{step}: monoton süre tüketimden düşülmedi"
            );
            assert!(t.mono_restricted_ms < requested_ms, "{step}");
        }
        other => panic!("{step}: durum ile görünüm uyuşmuyor: {other:?}"),
    }
}

fn random_duration(rng: &mut Rng) -> Option<i64> {
    match rng.below(10) {
        0 => None,
        1 => Some(0),
        2 => Some(-(rng.below(5000) as i64) - 1),
        3 => Some(1801 + rng.below(100_000) as i64),
        4 => Some(i64::MAX),
        5 => Some(1800),
        _ => Some(1 + rng.below(1800) as i64),
    }
}

/// Geçerli kaydı rastgele bozar: bayt değiştirme, kesme veya alan oynatma.
fn corrupt(rng: &mut Rng, json: &str) -> String {
    if json.is_empty() {
        return "{".to_string();
    }
    match rng.below(4) {
        0 => json[..rng.below(json.len() as u64) as usize].to_string(),
        1 => {
            let mut b = json.as_bytes().to_vec();
            let i = rng.below(b.len() as u64) as usize;
            b[i] = b"0123456789{}[]\":,x-"[rng.below(19) as usize];
            String::from_utf8_lossy(&b).into_owned()
        }
        2 => {
            let Ok(mut v) = serde_json::from_str::<serde_json::Value>(json) else {
                return json.to_string();
            };
            if let Some(r) = v.get_mut("restriction").and_then(|r| r.as_object_mut()) {
                let keys: Vec<String> = r.keys().filter(|k| *k != "reason").cloned().collect();
                if !keys.is_empty() {
                    let k = &keys[rng.below(keys.len() as u64) as usize];
                    let n = match rng.below(4) {
                        0 => 0,
                        1 => u64::MAX,
                        2 => rng.next(),
                        _ => r[k]
                            .as_u64()
                            .unwrap_or(0)
                            .wrapping_add(rng.below(10_000_000)),
                    };
                    r.insert(k.clone(), serde_json::json!(n));
                }
            }
            v.to_string()
        }
        _ => json.replacen("\"version\":1", &format!("\"version\":{}", rng.below(5)), 1),
    }
}

#[test]
fn random_operation_sequences_keep_every_invariant() {
    let policies = [
        RestrictionPolicy::DEFAULT,
        RestrictionPolicy::new(600, 1800, 60_000, false).unwrap(),
        RestrictionPolicy::new(30, 120, 5_000, true).unwrap(),
    ];
    let mut seen_restricted = 0u64;
    let mut seen_released = std::collections::BTreeSet::new();

    for seed in 1..=600u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let policy = policies[(seed % 3) as usize];
        let mut m = RestrictionMachine::new(policy);
        let mut clock = Clock {
            wall: 1_800_000_000_000 + rng.below(1_000_000),
            mono: rng.below(1_000_000),
            epoch: 1,
        };
        let mut tracked: Option<Tracked> = None;
        let mut next_id = 1u64;

        for n in 0..250 {
            let step = format!("tohum {seed} adım {n}");
            let was_restricted = m.is_restricted();
            match rng.below(100) {
                // Normal ilerleme: iki saat birlikte.
                0..=44 => {
                    let d = 1 + rng.below(30_000);
                    let before = clock;
                    clock.wall += d;
                    clock.mono += d;
                    let t = m.tick(&clock.sample());
                    if was_restricted && m.is_restricted() {
                        let tr = tracked.as_mut().unwrap();
                        tr.mono_restricted_ms += clock.mono - before.mono;
                    }
                    if let TransitionOutcome::Released(r) = t.outcome {
                        seen_released.insert(r.as_str());
                    }
                }
                // Uygulama: geçerli, geçersiz, tekrar.
                45..=59 => {
                    let id = if rng.chance(40) {
                        next_id
                    } else {
                        rng.below(next_id + 2)
                    };
                    next_id += 1;
                    let t = m.apply(
                        &ApplyRequest {
                            reason: RestrictionReason::DevFile,
                            request_id: id,
                            duration_secs: random_duration(&mut rng),
                        },
                        &clock.sample(),
                    );
                    match t.outcome {
                        TransitionOutcome::Applied => assert!(!was_restricted, "{step}"),
                        TransitionOutcome::AlreadyApplied
                        | TransitionOutcome::ApplyRejected(RejectReason::AlreadyRestricted) => {
                            assert!(was_restricted && m.is_restricted(), "{step}")
                        }
                        TransitionOutcome::ApplyRejected(_) => {
                            assert!(!m.is_restricted(), "{step}")
                        }
                        TransitionOutcome::Released(r) => {
                            assert_eq!(r, ReleaseReason::InvalidRequest, "{step}");
                            seen_released.insert(r.as_str());
                        }
                        other => panic!("{step}: {other:?}"),
                    }
                }
                // Duvar saati oynaması (ileri/geri, eşiğin altı ve üstü).
                60..=69 => {
                    let d = rng.below(180_000) as i64 - 90_000;
                    clock.wall = clock.wall.saturating_add_signed(d);
                    clock.mono += 1;
                    if let TransitionOutcome::Released(r) = m.tick(&clock.sample()).outcome {
                        seen_released.insert(r.as_str());
                    }
                    // Sapma sonrası süren kısıtlamada monoton süre sayılmaya devam eder.
                    if was_restricted && m.is_restricted() {
                        tracked.as_mut().unwrap().mono_restricted_ms += 1;
                    }
                }
                // Uyku/uyanma.
                70..=76 => {
                    let asleep = rng.below(900_000);
                    let before = clock.mono;
                    clock.wall += asleep;
                    if rng.chance(50) {
                        clock.mono += asleep;
                    }
                    let mut s = clock.sample();
                    s.resumed_from_suspend = rng.chance(70);
                    if let TransitionOutcome::Released(r) = m.tick(&s).outcome {
                        seen_released.insert(r.as_str());
                    }
                    if was_restricted && m.is_restricted() {
                        tracked.as_mut().unwrap().mono_restricted_ms += clock.mono - before;
                    }
                }
                // Süreç yeniden başlaması / yeniden başlatma: kayıttan yükleme.
                77..=86 => {
                    let json = m.to_json();
                    let same_epoch = rng.chance(30);
                    let before = clock.mono;
                    clock.wall += rng.below(400_000);
                    if same_epoch {
                        clock.mono += rng.below(400_000);
                    } else {
                        clock.epoch += 1;
                        clock.mono = rng.below(60_000);
                    }
                    let (restored, t) =
                        RestrictionMachine::restore(policy, Some(&json), &clock.sample());
                    if let TransitionOutcome::Released(r) = t.outcome {
                        assert!(!restored.is_restricted(), "{step}");
                        seen_released.insert(r.as_str());
                    }
                    assert!(
                        !restored.is_restricted() || was_restricted,
                        "{step}: kısıtlama yoktan doğdu"
                    );
                    m = restored;
                    if was_restricted && m.is_restricted() && same_epoch {
                        tracked.as_mut().unwrap().mono_restricted_ms += clock.mono - before;
                    }
                }
                // Bozuk kayıttan yükleme: kilit ya kalkar ya da sınırları aynen korur.
                87..=91 => {
                    let json = corrupt(&mut rng, &m.to_json());
                    let unchanged = json == m.to_json();
                    clock.wall += 1;
                    clock.mono += 1;
                    let (restored, _) =
                        RestrictionMachine::restore(policy, Some(&json), &clock.sample());
                    if restored.is_restricted() && !unchanged {
                        // Kendi içinde tutarlı bir değişiklik kabul edilebilir
                        // (ör. tüketim alanı); sınırlar yine geçerli olmalı.
                        let mut fresh = None;
                        check(&restored, &clock.sample(), &mut fresh, &step);
                    }
                    // Model sürekliliği için bozuk kayıt makineye geri konmaz.
                    if was_restricted {
                        m.tick(&clock.sample());
                        if m.is_restricted() {
                            tracked.as_mut().unwrap().mono_restricted_ms += 1;
                        }
                    }
                }
                // Zaman kanıtı kaybı: kilit kalamaz.
                92..=94 => {
                    let mut s = clock.sample();
                    match rng.below(3) {
                        0 => s.wall_ms = None,
                        1 => s.mono_ms = None,
                        _ => s.epoch = None,
                    }
                    let t = m.tick(&s);
                    assert!(!m.is_restricted(), "{step}: kanıt yokken kilit kaldı");
                    if was_restricted {
                        assert_eq!(
                            t.outcome,
                            TransitionOutcome::Released(ReleaseReason::TimeEvidenceLost)
                        );
                        seen_released.insert(ReleaseReason::TimeEvidenceLost.as_str());
                    }
                }
                // Oturum değişikliği: durum değişmez.
                95..=96 => {
                    let before = m.state().clone();
                    m.session_changed(Some(1), Some(2));
                    assert_eq!(*m.state(), before, "{step}");
                }
                // Dış serbest bırakma.
                _ => {
                    let t = m.release(ExternalRelease::Admin);
                    assert!(!m.is_restricted(), "{step}");
                    assert_eq!(
                        t.outcome,
                        if was_restricted {
                            TransitionOutcome::Released(ReleaseReason::AdminRelease)
                        } else {
                            TransitionOutcome::NotRestricted
                        }
                    );
                }
            }
            if m.is_restricted() {
                seen_restricted += 1;
            }
            check(&m, &clock.sample(), &mut tracked, &step);
        }
    }

    // Testin gerçekten kısıtlı durumları ve farklı serbest bırakma yollarını gezdiği doğrulanır.
    assert!(
        seen_restricted > 5_000,
        "yalnız {seen_restricted} kısıtlı adım"
    );
    for reason in [
        "expired",
        "hard_deadline",
        "clock_changed",
        "clock_backwards",
        "time_evidence_lost",
        "epoch_changed",
        "invalid_request",
    ] {
        assert!(
            seen_released.contains(reason),
            "hiç görülmedi: {reason} ({seen_released:?})"
        );
    }
}

#[test]
fn no_serialized_input_can_produce_a_lock_beyond_the_limits() {
    // Rastgele ve bozulmuş kayıtlar: sonuç ya Free ya da sınırları içinde bir kısıtlama.
    let mut rng = Rng(0xDEAD_BEEF_1234_5678);
    let policy = RestrictionPolicy::DEFAULT;
    let now = Clock {
        wall: 1_800_000_500_000,
        mono: 500_000,
        epoch: 9,
    };
    let mut base = RestrictionMachine::new(policy);
    base.apply(
        &ApplyRequest {
            reason: RestrictionReason::DevFile,
            request_id: 1,
            duration_secs: Some(1800),
        },
        &Clock {
            wall: 1_800_000_000_000,
            mono: 0,
            epoch: 9,
        }
        .sample(),
    );
    let valid = base.to_json();
    let mut still_locked = 0;
    for i in 0..20_000 {
        let mut json = valid.clone();
        for _ in 0..=rng.below(3) {
            json = corrupt(&mut rng, &json);
        }
        let (m, t) = RestrictionMachine::restore(policy, Some(&json), &now.sample());
        match m.snapshot(&now.sample()).state {
            SnapshotState::Free => {
                assert!(
                    matches!(
                        t.outcome,
                        TransitionOutcome::Released(_) | TransitionOutcome::Unchanged
                    ),
                    "{i}: {json}"
                );
            }
            SnapshotState::Restricted {
                requested_secs,
                remaining_ms,
                applied_wall_ms,
                hard_deadline_wall_ms,
                ..
            } => {
                still_locked += 1;
                assert!(requested_secs <= MAX_DURATION_SECS, "{i}: {json}");
                assert!(remaining_ms <= 1_800_000, "{i}: {json}");
                assert_eq!(
                    hard_deadline_wall_ms,
                    applied_wall_ms + u64::from(requested_secs) * 1000
                );
                assert!(
                    hard_deadline_wall_ms > now.wall,
                    "{i}: son tarihi geçmiş kilit"
                );
                assert!(
                    hard_deadline_wall_ms <= now.wall + 1_800_000,
                    "{i}: şimdiden 30 dk'dan uzağa kilit: {json}"
                );
            }
        }
    }
    // Bozulmaların çoğu kilidi kaldırır; kalanlar yalnız kendi içinde tutarlı olanlardır.
    assert!(still_locked < 20_000 / 2, "{still_locked}");
}
