//! Politika sonucunun saf hesabı (P1.F, ADR-0017).
//!
//! Girdi: geçerli politika, gün anahtarı, yerel saniye, bugünün **aktif**
//! kullanımı ve mola durumu. Çıktı: [`PolicyEvaluation`].
//!
//! - Yalnız hesaplar. Kısıtlama uygulamaz, kısıtlama motorunu çağırmaz
//!   (`enforcement = DISPLAY_ONLY`).
//! - Öncelik: izinli saat dışı → günlük limit → mola → izinli.
//! - Bir sonraki izinli aralık en çok 7 gün ileriye aranır.
//! - Yaz saati geçişinde "aralığın bitmesine kalan" süre o gün bir saat
//!   sapabilir; her ölçümde yerel saatten yeniden hesaplandığı için geçiş
//!   anında kendiliğinden düzelir. Günlük limit monoton aktif süreyle
//!   sayıldığından 23 / 25 saatlik günlerden etkilenmez.

use crate::breaks::BreakState;
use crate::calendar::LocalDate;
use crate::policy::Policy;
use crate::schedule::{day_kind, weekday_index};
use ipc_protocol::{
    BreakPhase, PolicyEnforcement, PolicyEvaluation, PolicyVerdict, POLICY_EVALUATION_VERSION,
};

pub const SECONDS_PER_DAY: u32 = 86_400;

#[derive(Debug, Clone)]
pub struct EvalInput {
    /// Kullanımın yazıldığı gün (motorun gün anahtarı).
    pub day: LocalDate,
    /// Yerel duvar saati, gün içi saniye (0…86399).
    pub second_of_day: u32,
    pub active_today_ms: u64,
    pub brk: BreakState,
    pub degraded: Vec<String>,
}

/// Unix ms ve UTC farkından yerel gün içi saniye.
pub fn second_of_day(wall_ms: u64, utc_offset_min: i32) -> u32 {
    let local = (wall_ms / 1000) as i64 + i64::from(utc_offset_min) * 60;
    local.rem_euclid(i64::from(SECONDS_PER_DAY)) as u32
}

/// `from` gününün `second` anından sonra açılan ilk izinli aralık:
/// (kalan saniye, yerel başlangıç dakikası).
fn next_opening(policy: &Policy, from: LocalDate, second: u32) -> Option<(u64, u16)> {
    if let Some(w) = policy.schedule.rule_for(from).windows {
        if let Some(start) = w.next_start_after(second) {
            return Some((u64::from(u32::from(start) * 60 - second), start));
        }
    }
    let to_midnight = u64::from(SECONDS_PER_DAY - second);
    for ahead in 1..=7i64 {
        let offset = to_midnight + (ahead as u64 - 1) * u64::from(SECONDS_PER_DAY);
        match policy.schedule.rule_for(from.add_days(ahead)).windows {
            None => return Some((offset, 0)),
            Some(w) => {
                if let Some((start, _)) = w.as_slice().first() {
                    return Some((offset + u64::from(*start) * 60, *start));
                }
            }
        }
    }
    None
}

pub fn evaluate(policy: &Policy, input: &EvalInput) -> PolicyEvaluation {
    let second = input.second_of_day.min(SECONDS_PER_DAY - 1);
    let wd = weekday_index(input.day);
    let rule = policy.schedule.rule_for(input.day);
    let limit_secs = u64::from(policy.limit_secs_for(input.day));
    let used_secs = input.active_today_ms / 1000;
    let remaining_secs = limit_secs.saturating_sub(used_secs);

    let (in_window, window_ends_in_secs) = match rule.windows {
        None => (true, None),
        Some(w) => match w.containing(second) {
            Some(end) => (true, Some(u64::from(u32::from(end) * 60 - second))),
            None => (false, None),
        },
    };
    let break_due = input.brk.phase == BreakPhase::BreakDue;
    let verdict = if !in_window {
        PolicyVerdict::OutsideAllowedHours
    } else if remaining_secs == 0 {
        PolicyVerdict::DailyLimitReached
    } else if break_due {
        PolicyVerdict::BreakTime
    } else {
        PolicyVerdict::Allowed
    };
    let (next_window_in_secs, next_window_start_min) = if in_window {
        (None, None)
    } else {
        match next_opening(policy, input.day, second) {
            Some((secs, start)) => (Some(secs), Some(start)),
            None => (None, None),
        }
    };
    let usage_allowed = verdict == PolicyVerdict::Allowed;
    let usable_now_secs = if usage_allowed {
        let mut usable = remaining_secs;
        if let Some(ms) = input.brk.next_break_in_ms(policy) {
            // Mola hesabı ms tutar; 0'a yuvarlanmış bir değer "izinli" ile çelişmesin.
            usable = usable.min(ms.div_ceil(1000).max(1));
        }
        if let Some(w) = window_ends_in_secs {
            usable = usable.min(w);
        }
        usable.max(1)
    } else {
        0
    };

    PolicyEvaluation {
        version: POLICY_EVALUATION_VERSION,
        verdict,
        usage_allowed,
        enforcement: PolicyEnforcement::DisplayOnly,
        day_kind: day_kind(wd),
        weekday: wd as u8 + 1,
        local_minute: (second / 60) as u16,
        limit_secs,
        used_secs,
        remaining_secs,
        allowed_windows: rule
            .windows
            .map(|w| w.as_slice().iter().map(|(a, b)| [*a, *b]).collect()),
        window_ends_in_secs,
        next_window_in_secs,
        next_window_start_min,
        usable_now_secs,
        degraded: input.degraded.clone(),
    }
}

/// Kısıtlama motoruna verilebilecek **öneri** (ADR-0017 §6). P1.F'de hiçbir
/// yerden çağrılıp uygulanmaz; entegrasyon sözleşmesini ve fail-open kuralını
/// sınanabilir kılmak için vardır.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnforcementAdvice {
    /// Kısıtlama istenmez.
    None,
    /// Sonuç kısıtlama gerektirirdi ama güvenilir değil: kısıtlama istenmez.
    WithheldDegraded,
    /// Kısıtlama istenebilir; `max_secs` üst sınırdır (yoksa motorun kendi
    /// üst sınırı geçerlidir).
    Restrict {
        verdict: PolicyVerdict,
        max_secs: Option<u64>,
    },
}

pub fn enforcement_advice(
    e: &PolicyEvaluation,
    break_remaining_secs: Option<u64>,
) -> EnforcementAdvice {
    if e.validate().is_err() {
        return EnforcementAdvice::WithheldDegraded;
    }
    if e.usage_allowed {
        return EnforcementAdvice::None;
    }
    if !e.degraded.is_empty() {
        return EnforcementAdvice::WithheldDegraded;
    }
    let max_secs = match e.verdict {
        PolicyVerdict::BreakTime => break_remaining_secs,
        PolicyVerdict::OutsideAllowedHours => e.next_window_in_secs,
        _ => None,
    };
    EnforcementAdvice::Restrict {
        verdict: e.verdict,
        max_secs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::{parse_dev_policy, BUILTIN_DEFAULT};
    use crate::schedule::{WeekSchedule, Windows};
    use ipc_protocol::DayKind;

    fn d(s: &str) -> LocalDate {
        LocalDate::parse(s).unwrap()
    }

    const FRI: &str = "2026-12-25";
    const SAT: &str = "2026-12-26";
    const SUN: &str = "2026-12-27";
    const MON: &str = "2026-12-28";

    fn at(h: u32, m: u32, s: u32) -> u32 {
        h * 3600 + m * 60 + s
    }

    fn input(day: &str, second: u32, active_secs: u64) -> EvalInput {
        EvalInput {
            day: d(day),
            second_of_day: second,
            active_today_ms: active_secs * 1000,
            brk: BreakState::default(),
            degraded: vec![],
        }
    }

    fn policy(extra: &str) -> Policy {
        let json = format!(
            r#"{{"kind":"kindora-dev-policy","dev_only":true,"version":1,
            "daily_limit_secs":7200,"break_interval_secs":1800,"break_duration_secs":300,
            "first_warning_secs":300,"final_warning_secs":60,"idle_threshold_secs":300{extra}}}"#
        );
        parse_dev_policy(json.as_bytes()).unwrap_or_else(|e| panic!("{e}: {json}"))
    }

    fn check(p: &Policy, i: &EvalInput) -> PolicyEvaluation {
        let e = evaluate(p, i);
        assert_eq!(e.validate(), Ok(()), "{e:?}");
        assert_eq!(e.enforcement, PolicyEnforcement::DisplayOnly);
        e
    }

    #[test]
    fn without_rules_usage_is_allowed_all_day_up_to_the_limit() {
        let p = BUILTIN_DEFAULT;
        for second in [0, at(3, 0, 0), at(12, 0, 0), SECONDS_PER_DAY - 1] {
            let e = check(&p, &input(FRI, second, 600));
            assert_eq!(e.verdict, PolicyVerdict::Allowed);
            assert_eq!(e.allowed_windows, None);
            assert_eq!(e.window_ends_in_secs, None);
            assert_eq!(
                (e.limit_secs, e.used_secs, e.remaining_secs),
                (7200, 600, 6600)
            );
            // Sonraki mola 30 dk aktif kullanım sonra: günlük haktan küçük.
            assert_eq!(e.usable_now_secs, 1800);
        }
        // Saniye sınır dışıysa günün son saniyesine sabitlenir.
        assert_eq!(check(&p, &input(FRI, 999_999, 0)).local_minute, 1439);
    }

    #[test]
    fn daily_limit_boundary_is_exact() {
        let p = BUILTIN_DEFAULT;
        let e = check(&p, &input(FRI, at(12, 0, 0), 7199));
        assert_eq!(e.verdict, PolicyVerdict::Allowed);
        assert_eq!((e.remaining_secs, e.usable_now_secs), (1, 1));

        let e = check(&p, &input(FRI, at(12, 0, 0), 7200));
        assert_eq!(e.verdict, PolicyVerdict::DailyLimitReached);
        assert!(!e.usage_allowed);
        assert_eq!((e.remaining_secs, e.usable_now_secs), (0, 0));

        let e = check(&p, &input(FRI, at(12, 0, 0), 90_000));
        assert_eq!(e.verdict, PolicyVerdict::DailyLimitReached);
        assert_eq!((e.used_secs, e.remaining_secs), (90_000, 0));

        // Milisaniye kesirleri kullanımı yukarı yuvarlamaz.
        let mut i = input(FRI, at(12, 0, 0), 0);
        i.active_today_ms = 7_199_999;
        assert_eq!(check(&p, &i).verdict, PolicyVerdict::Allowed);
    }

    #[test]
    fn weekday_and_weekend_limits_follow_the_day_key() {
        let p = policy(r#","weekday_limit_secs":3600,"weekend_limit_secs":10800"#);
        for (day, limit, kind, wd) in [
            (FRI, 3600, DayKind::Weekday, 5),
            (SAT, 10_800, DayKind::Weekend, 6),
            (SUN, 10_800, DayKind::Weekend, 7),
            (MON, 3600, DayKind::Weekday, 1),
        ] {
            let e = check(&p, &input(day, at(12, 0, 0), 3600));
            assert_eq!(
                (e.limit_secs, e.day_kind, e.weekday),
                (limit, kind, wd),
                "{day}"
            );
            assert_eq!(
                e.verdict,
                if limit == 3600 {
                    PolicyVerdict::DailyLimitReached
                } else {
                    PolicyVerdict::Allowed
                }
            );
        }
        // Yalnız hafta sonu verilirse hafta içi genel limit geçerlidir.
        let p = policy(r#","weekend_limit_secs":10800"#);
        assert_eq!(check(&p, &input(FRI, 0, 0)).limit_secs, 7200);
        assert_eq!(check(&p, &input(SAT, 0, 0)).limit_secs, 10_800);
    }

    #[test]
    fn a_day_in_the_schedule_overrides_the_weekday_and_weekend_rules() {
        let p = policy(
            r#","weekday_limit_secs":3600,"weekend_limit_secs":10800,
               "allowed_hours":{"weekday":[["16:00","20:00"]],"weekend":[["09:00","22:00"]]},
               "schedule":{"fri":{"limit_secs":5400},"sun":{"allowed_hours":[]},
                           "mon":{"limit_secs":1800,"allowed_hours":[["07:00","08:00"],["17:00","19:00"]]}}"#,
        );
        let e = check(&p, &input(FRI, at(17, 0, 0), 0));
        assert_eq!(e.limit_secs, 5400);
        assert_eq!(e.allowed_windows, Some(vec![[960, 1200]]));
        let e = check(&p, &input(SAT, at(17, 0, 0), 0));
        assert_eq!(
            (e.limit_secs, e.allowed_windows),
            (10_800, Some(vec![[540, 1320]]))
        );
        // Pazar: izinli saat yok; limit hafta sonu kuralından.
        let e = check(&p, &input(SUN, at(17, 0, 0), 0));
        assert_eq!(e.verdict, PolicyVerdict::OutsideAllowedHours);
        assert_eq!((e.limit_secs, e.allowed_windows), (10_800, Some(vec![])));
        // Pazartesi 07:00'de açılır: 7 saat + 7 saat.
        assert_eq!(
            e.next_window_in_secs,
            Some(u64::from(at(7, 0, 0) + at(7, 0, 0)))
        );
        assert_eq!(e.next_window_start_min, Some(420));
        let e = check(&p, &input(MON, at(7, 30, 0), 0));
        assert_eq!(e.limit_secs, 1800);
        assert_eq!(e.allowed_windows, Some(vec![[420, 480], [1020, 1140]]));
    }

    #[test]
    fn allowed_hours_use_half_open_ranges_to_the_second() {
        let p = policy(r#","allowed_hours":{"weekday":[["07:00","08:00"],["16:00","20:00"]]}"#);
        let e = check(&p, &input(FRI, at(6, 59, 59), 0));
        assert_eq!(e.verdict, PolicyVerdict::OutsideAllowedHours);
        assert_eq!(
            (e.next_window_in_secs, e.next_window_start_min),
            (Some(1), Some(420))
        );
        assert_eq!(e.usable_now_secs, 0);

        let e = check(&p, &input(FRI, at(7, 0, 0), 0));
        assert_eq!(e.verdict, PolicyVerdict::Allowed);
        assert_eq!(e.window_ends_in_secs, Some(3600));
        // Aralığın sonu, moladan ve günlük haktan daha yakınsa belirleyicidir.
        let e = check(&p, &input(FRI, at(7, 59, 59), 0));
        assert_eq!(e.verdict, PolicyVerdict::Allowed);
        assert_eq!((e.window_ends_in_secs, e.usable_now_secs), (Some(1), 1));

        let e = check(&p, &input(FRI, at(8, 0, 0), 0));
        assert_eq!(e.verdict, PolicyVerdict::OutsideAllowedHours);
        assert_eq!(e.next_window_in_secs, Some(8 * 3600));
        assert_eq!(e.next_window_start_min, Some(960));

        // Son aralıktan sonra: yarın (Cumartesi) saat kısıtı yok → gece yarısı.
        let e = check(&p, &input(FRI, at(20, 0, 0), 0));
        assert_eq!(e.verdict, PolicyVerdict::OutsideAllowedHours);
        assert_eq!(
            (e.next_window_in_secs, e.next_window_start_min),
            (Some(4 * 3600), Some(0))
        );
        let e = check(&p, &input(FRI, SECONDS_PER_DAY - 1, 0));
        assert_eq!(e.next_window_in_secs, Some(1));
    }

    #[test]
    fn a_window_may_cover_the_whole_day_or_end_at_midnight() {
        let p = policy(
            r#","allowed_hours":{"weekday":[["00:00","24:00"]],"weekend":[["22:00","24:00"]]}"#,
        );
        let e = check(&p, &input(FRI, 0, 0));
        assert_eq!(e.verdict, PolicyVerdict::Allowed);
        assert_eq!(e.window_ends_in_secs, Some(86_400));
        let e = check(&p, &input(SAT, SECONDS_PER_DAY - 1, 0));
        assert_eq!(e.verdict, PolicyVerdict::Allowed);
        assert_eq!(e.window_ends_in_secs, Some(1));
    }

    #[test]
    fn the_next_opening_is_searched_at_most_a_week_ahead() {
        let mut p = BUILTIN_DEFAULT;
        p.schedule = WeekSchedule::NONE;
        for day in &mut p.schedule.days {
            day.windows = Some(Windows::EMPTY);
        }
        let e = check(&p, &input(FRI, at(12, 0, 0), 0));
        assert_eq!(e.verdict, PolicyVerdict::OutsideAllowedHours);
        assert_eq!(
            (e.next_window_in_secs, e.next_window_start_min),
            (None, None)
        );

        // Yalnız Perşembe 10:00–11:00: Cuma 12:00'den 6 gün sonra.
        p.schedule.days[3].windows = Some(Windows::new(&[(600, 660)]).unwrap());
        let e = check(&p, &input(FRI, at(12, 0, 0), 0));
        assert_eq!(
            e.next_window_in_secs,
            Some(u64::from(at(12, 0, 0)) + 5 * 86_400 + 600 * 60)
        );
        assert_eq!(e.next_window_start_min, Some(600));
        // Aynı gün, aralık bittikten sonra: tam bir hafta sonraki aralık.
        let thu = "2026-12-24";
        let e = check(&p, &input(thu, at(11, 0, 0), 0));
        assert_eq!(e.next_window_in_secs, Some(7 * 86_400 - 3600));
    }

    #[test]
    fn verdict_priority_is_hours_then_limit_then_break() {
        let p = policy(r#","allowed_hours":{"weekday":[["16:00","20:00"]]}"#);
        let due = BreakState {
            phase: BreakPhase::BreakDue,
            active_since_break_ms: 1_800_000,
            seq: 1,
            ..BreakState::default()
        };
        let mut i = input(FRI, at(12, 0, 0), 7200);
        i.brk = due;
        assert_eq!(check(&p, &i).verdict, PolicyVerdict::OutsideAllowedHours);
        i.second_of_day = at(17, 0, 0);
        assert_eq!(check(&p, &i).verdict, PolicyVerdict::DailyLimitReached);
        i.active_today_ms = 1_800_000;
        let e = check(&p, &i);
        assert_eq!(e.verdict, PolicyVerdict::BreakTime);
        assert_eq!(e.usable_now_secs, 0);
        assert_eq!(e.remaining_secs, 5400);
        i.brk = BreakState::default();
        assert_eq!(check(&p, &i).verdict, PolicyVerdict::Allowed);
    }

    #[test]
    fn after_a_break_the_usable_time_is_recomputed_from_all_limits() {
        let p = BUILTIN_DEFAULT; // 120 dk limit, 30 dk aralık
        let mut i = input(FRI, at(12, 0, 0), 1800);
        i.brk = BreakState {
            phase: BreakPhase::BreakComplete,
            seq: 1,
            ..BreakState::default()
        };
        let e = check(&p, &i);
        assert_eq!(e.verdict, PolicyVerdict::Allowed);
        assert_eq!((e.remaining_secs, e.usable_now_secs), (5400, 1800));

        // Günlük hak moladan önce bitecekse o belirleyicidir.
        i.active_today_ms = 7_000_000;
        assert_eq!(check(&p, &i).usable_now_secs, 200);

        // Sonraki molaya 0,4 sn kaldı: izinli iken 0 gösterilmez.
        i.active_today_ms = 0;
        i.brk = BreakState {
            active_since_break_ms: 1_799_600,
            ..BreakState::default()
        };
        assert_eq!(check(&p, &i).usable_now_secs, 1);
    }

    #[test]
    fn degraded_codes_are_carried_and_block_enforcement_advice() {
        let p = BUILTIN_DEFAULT;
        let mut i = input(FRI, at(12, 0, 0), 7200);
        let e = check(&p, &i);
        assert_eq!(
            enforcement_advice(&e, None),
            EnforcementAdvice::Restrict {
                verdict: PolicyVerdict::DailyLimitReached,
                max_secs: None
            }
        );
        i.degraded = vec!["CLOCK_ADJUSTED".into(), "STORAGE_NOT_PERSISTENT".into()];
        let e = check(&p, &i);
        assert_eq!(e.verdict, PolicyVerdict::DailyLimitReached);
        assert_eq!(e.degraded.len(), 2);
        assert_eq!(
            enforcement_advice(&e, None),
            EnforcementAdvice::WithheldDegraded
        );

        // İzinliyken öneri yok; mola ve saat dışı sonuçları süreyle sınırlıdır.
        i.active_today_ms = 0;
        i.degraded.clear();
        assert_eq!(
            enforcement_advice(&check(&p, &i), None),
            EnforcementAdvice::None
        );
        i.brk.phase = BreakPhase::BreakDue;
        assert_eq!(
            enforcement_advice(&check(&p, &i), Some(240)),
            EnforcementAdvice::Restrict {
                verdict: PolicyVerdict::BreakTime,
                max_secs: Some(240)
            }
        );
        let hours = policy(r#","allowed_hours":{"weekday":[["16:00","20:00"]]}"#);
        i.brk = BreakState::default();
        assert_eq!(
            enforcement_advice(&check(&hours, &i), None),
            EnforcementAdvice::Restrict {
                verdict: PolicyVerdict::OutsideAllowedHours,
                max_secs: Some(4 * 3600)
            }
        );
        // Tutarsız bir değerlendirme hiçbir zaman kısıtlama önerisi üretmez.
        let mut broken = check(&p, &input(FRI, 0, 7200));
        broken.usage_allowed = true;
        assert_eq!(
            enforcement_advice(&broken, None),
            EnforcementAdvice::WithheldDegraded
        );
    }

    #[test]
    fn local_second_follows_the_utc_offset_including_dst_and_negative_offsets() {
        // 2026-03-29 00:59:59 UTC → Berlin 01:59:59 (UTC+1), bir saniye sonra 03:00:00 (UTC+2).
        let t = 1_774_745_999_000u64;
        assert_eq!(second_of_day(t, 60), at(1, 59, 59));
        assert_eq!(second_of_day(t + 1000, 120), at(3, 0, 0));
        // Geri alma: 02:59:59 (UTC+2) → 02:00:00 (UTC+1); saat ikinci kez yaşanır.
        assert_eq!(second_of_day(t, 120), at(2, 59, 59));
        assert_eq!(second_of_day(t + 1000, 60), at(2, 0, 0));
        // Negatif fark ve gün sınırı.
        assert_eq!(second_of_day(3_600_000, -120), at(23, 0, 0));
        assert_eq!(second_of_day(0, 0), 0);
        assert_eq!(second_of_day(0, 14 * 60), at(14, 0, 0));
    }

    #[test]
    fn every_generated_evaluation_is_internally_consistent() {
        let policies = [
            BUILTIN_DEFAULT,
            policy(r#","weekday_limit_secs":60,"weekend_limit_secs":86400"#),
            policy(
                r#","allowed_hours":{"weekday":[["00:00","00:01"],["23:59","24:00"]],"weekend":[]}"#,
            ),
            policy(r#","schedule":{"wed":{"limit_secs":60,"allowed_hours":[["12:00","12:01"]]}}"#),
        ];
        let phases = [
            BreakPhase::Normal,
            BreakPhase::FirstWarning,
            BreakPhase::FinalWarning,
            BreakPhase::BreakDue,
            BreakPhase::BreakComplete,
        ];
        let mut n = 0;
        for p in &policies {
            for day in 0..7 {
                for second in [
                    0, 59, 60, 61, 43_199, 43_200, 43_260, 86_339, 86_340, 86_399,
                ] {
                    for active_ms in [
                        0,
                        59_999,
                        60_000,
                        7_199_999,
                        7_200_000,
                        86_400_000,
                        u64::MAX / 2,
                    ] {
                        for phase in phases {
                            let i = EvalInput {
                                day: d(FRI).add_days(day),
                                second_of_day: second,
                                active_today_ms: active_ms,
                                brk: BreakState {
                                    phase,
                                    active_since_break_ms: active_ms % 1_800_000,
                                    ..BreakState::default()
                                },
                                degraded: vec![],
                            };
                            check(p, &i);
                            n += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(n, 4 * 7 * 10 * 7 * 5);
    }
}
