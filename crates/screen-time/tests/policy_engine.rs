//! Yerel süre politikası motoru (P1.F, ADR-0017): motor + gerçek SQLite ile
//! benzetilmiş saat senaryoları.
//!
//! Saat, saat dilimi ve kullanıcı etkinliği burada **taklit edilir**; bu
//! testler gerçek Windows kabulü değildir.

use ipc_protocol::{
    BreakPhase, DayKind, MeasurementInfo, MeasurementSource, PolicyEnforcement, PolicyEvaluation,
    PolicyStatus, PolicyVerdict, ScreenTimeStatus, UsageState,
};
use screen_time::accounting::Ctx;
use screen_time::calendar::LocalDate;
use screen_time::engine::{Engine, LifecycleEvent, Piece, TickInput};
use screen_time::evaluate::{enforcement_advice, EnforcementAdvice};
use screen_time::policy::{resolve, DevFileRead, Resolution, StoredPolicy};
use screen_time::store::{Store, COMPATIBLE_SCHEMA_VERSION, DB_FILE_NAME, SCHEMA_VERSION};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const S: u64 = 1000;
/// 2026-12-25 (Cuma) 00:00:00 UTC.
const FRIDAY_UTC: u64 = 1_798_156_800_000;
const TR: i32 = 180;

/// Cuma günü yerel `h:m:s` (UTC+3) için Unix ms.
fn friday(h: u64, m: u64, s: u64) -> u64 {
    FRIDAY_UTC + (h * 3600 + m * 60 + s) * S - TR as u64 * 60 * S
}

static SEQ: AtomicU32 = AtomicU32::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "kd-pf-{}-{}-{tag}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn local_date(wall_ms: u64, offset_min: i32) -> LocalDate {
    let secs = wall_ms as i64 / 1000 + i64::from(offset_min) * 60;
    LocalDate::from_days(secs.div_euclid(86_400))
}

/// Kısa süreli DEV politikası: 10 dk genel limit, 3 dk'da bir 1 dk mola,
/// 60 sn boşta eşiği; `extra` P1.F kurallarını ekler.
fn file(version: u32, extra: &str) -> Vec<u8> {
    format!(
        r#"{{"kind":"kindora-dev-policy","dev_only":true,"version":{version},
        "daily_limit_secs":600,"break_interval_secs":180,"break_duration_secs":60,
        "first_warning_secs":60,"final_warning_secs":20,"idle_threshold_secs":60{extra}}}"#
    )
    .into_bytes()
}

/// [`policy`], ama mola aralığı 1 saat (mola senaryoyu etkilemesin).
fn policy_without_breaks(extra: &str) -> Resolution {
    let text = String::from_utf8(file(1, extra)).unwrap().replace(
        "\"break_interval_secs\":180",
        "\"break_interval_secs\":3600",
    );
    let r = resolve(&DevFileRead::Content(text.into_bytes()), None);
    assert_eq!(r.info.status, PolicyStatus::Ok, "{:?}", r.detail);
    r
}

fn policy(extra: &str) -> Resolution {
    let r = resolve(&DevFileRead::Content(file(1, extra)), None);
    assert_eq!(r.info.status, PolicyStatus::Ok, "{:?}", r.detail);
    r
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum User {
    Busy,
    Away,
    Locked,
    ApiError,
    NoHelper,
}

struct Sim {
    dir: Option<PathBuf>,
    store: Store,
    engine: Engine,
    policy: Resolution,
    mono: u64,
    wall: u64,
    offset: i32,
    last_input: u64,
    pieces: Vec<Piece>,
    events: Vec<LifecycleEvent>,
    since_flush: u64,
    resumed: bool,
}

impl Sim {
    fn start(dir: Option<&Path>, policy: Resolution, wall: u64) -> Sim {
        let mut store = Store::open(dir, "policy-run", wall);
        let today = screen_time::day::starting_day(local_date(wall, TR), store.latest_usage_day());
        let brk = store
            .load_break()
            .map(|(b, saved)| b.restore_after_downtime(wall.saturating_sub(saved), &policy.active))
            .unwrap_or_default();
        let engine = Engine::new(
            &policy,
            store.info().clone(),
            today,
            store.load_day(today),
            brk,
        );
        let events = store
            .take_startup_notes()
            .into_iter()
            .map(|(kind, detail)| LifecycleEvent {
                wall_ms: wall,
                kind,
                detail,
            })
            .collect();
        let mut sim = Sim {
            dir: dir.map(Path::to_path_buf),
            store,
            engine,
            policy,
            mono: 10_000,
            wall,
            offset: TR,
            last_input: 0,
            pieces: vec![],
            events,
            since_flush: 0,
            resumed: false,
        };
        sim.step(User::NoHelper);
        sim
    }

    fn step(&mut self, user: User) {
        if user == User::Busy && self.mono.is_multiple_of(2 * S) {
            self.last_input = self.mono;
        }
        let info = |reason: Option<&str>| MeasurementInfo {
            source: if reason == Some("NO_HELPER") {
                MeasurementSource::None
            } else {
                MeasurementSource::SessionHelper
            },
            last_report_age_ms: Some(500),
            unknown_reason: reason.map(str::to_owned),
            reporter: None,
            competing_reports: 0,
        };
        let (ctx, measurement) = match user {
            User::Busy | User::Away => (
                Ctx::Observing {
                    last_input_ms: (self.last_input > 0).then_some(self.last_input),
                },
                info(None),
            ),
            User::Locked => (Ctx::Blocked(UsageState::SessionLocked), info(None)),
            User::ApiError => (
                Ctx::Blocked(UsageState::Unknown),
                info(Some("IDLE_API_FAILED")),
            ),
            User::NoHelper => (Ctx::Blocked(UsageState::Unknown), info(Some("NO_HELPER"))),
        };
        let input = TickInput {
            mono_ms: self.mono,
            wall_ms: self.wall,
            local: local_date(self.wall, self.offset),
            utc_offset_min: self.offset,
            ctx,
            gap_state: if self.resumed {
                UsageState::Suspended
            } else {
                UsageState::Unknown
            },
            suspended_since_last: std::mem::take(&mut self.resumed),
            measurement,
        };
        let store = &self.store;
        let out = self.engine.tick(&input, &mut |d| store.load_day(d));
        self.pieces.extend(out.pieces);
        self.events.extend(out.events);
        self.since_flush += 1;
        if self.since_flush >= 15 || out.day_changed.is_some() {
            self.flush();
        }
    }

    fn flush(&mut self) {
        let adjusted = self
            .engine
            .clock_adjusted_today()
            .then(|| self.engine.today().0);
        self.store
            .flush(
                &self.pieces,
                &self.events,
                &self.engine.break_state(),
                adjusted,
                self.wall,
            )
            .expect("flush");
        self.pieces.clear();
        self.events.clear();
        self.since_flush = 0;
    }

    fn run(&mut self, user: User, secs: u64) {
        for _ in 0..secs {
            self.mono += S;
            self.wall += S;
            self.step(user);
        }
    }

    fn sleep(&mut self, secs: u64) {
        self.mono += secs * S;
        self.wall += secs * S;
        self.resumed = true;
        self.step(User::Away);
    }

    fn status(&self) -> ScreenTimeStatus {
        self.engine.status(self.wall)
    }

    /// Durumdaki değerlendirme; her okunuşta tutarlılığı denetlenir.
    fn eval(&self) -> PolicyEvaluation {
        let s = self.status();
        let e = s.evaluation.clone().expect("evaluation present");
        assert_eq!(e.validate(), Ok(()), "{e:?}");
        assert_eq!(e.enforcement, PolicyEnforcement::DisplayOnly);
        // Üst düzey alanlar ile değerlendirme tek kaynaktan gelir.
        assert_eq!(e.limit_secs, s.daily_limit_secs);
        assert_eq!(e.remaining_secs, s.remaining_secs);
        assert_eq!(e.used_secs, s.today.active_secs);
        assert_eq!(e.verdict == PolicyVerdict::BreakTime, {
            s.break_phase == BreakPhase::BreakDue
                && e.remaining_secs > 0
                && e.next_window_in_secs.is_none()
        });
        e
    }

    fn restart(mut self, downtime_secs: u64) -> Sim {
        self.flush();
        let dir = self.dir.clone();
        let wall = self.wall + downtime_secs * S;
        let policy = self.policy.clone();
        drop(self);
        Sim::start(dir.as_deref(), policy, wall)
    }
}

#[test]
fn the_default_configuration_computes_a_verdict_and_enforces_nothing() {
    let mut sim = Sim::start(None, resolve(&DevFileRead::Missing, None), friday(12, 0, 0));
    sim.run(User::Busy, 30);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert_eq!((e.day_kind, e.weekday), (DayKind::Weekday, 5));
    assert_eq!(e.local_minute, 12 * 60);
    assert_eq!(e.limit_secs, 7200);
    assert_eq!(e.allowed_windows, None);
    assert_eq!(e.enforcement, PolicyEnforcement::DisplayOnly);
}

#[test]
fn restarting_the_agent_cannot_reset_the_daily_limit() {
    let dir = temp_dir("restart");
    let mut sim = Sim::start(
        Some(&dir),
        policy(r#","weekday_limit_secs":120"#),
        friday(12, 0, 0),
    );
    sim.run(User::Busy, 100);
    assert_eq!(sim.eval().verdict, PolicyVerdict::Allowed);
    sim.run(User::Busy, 40);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::DailyLimitReached);
    assert_eq!(
        (e.limit_secs, e.remaining_secs, e.usable_now_secs),
        (120, 0, 0)
    );
    let used = e.used_secs;

    // Art arda yeniden başlatma, kısa ve uzun kesintiyle: hak geri gelmez.
    for downtime in [0, 30, 3600] {
        sim = sim.restart(downtime);
        let e = sim.eval();
        assert_eq!(e.verdict, PolicyVerdict::DailyLimitReached, "{downtime}");
        assert_eq!(e.remaining_secs, 0);
        assert!(e.used_secs >= used, "{} < {used}", e.used_secs);
        sim.run(User::NoHelper, 5);
        assert_eq!(sim.eval().verdict, PolicyVerdict::DailyLimitReached);
    }
    // Kayıt aralığı dolmadan (son kayıttan sonra) kapanma en çok bir aralık
    // kaybettirir; limiti aşmış bir günü yeniden izinli yapmaz.
    sim.run(User::Busy, 10);
    let dir2 = sim.dir.clone();
    let (wall, pol) = (sim.wall, sim.policy.clone());
    drop(sim); // flush yok: ani kapanma
    let mut sim = Sim::start(dir2.as_deref(), pol, wall + 5 * S);
    assert_eq!(sim.eval().verdict, PolicyVerdict::DailyLimitReached);
    sim.flush();
    assert_eq!(sim.store.count_events("LIMIT_REACHED"), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn midnight_starts_a_new_allowance_with_the_new_days_rule() {
    let dir = temp_dir("rollover");
    // Cuma 23:57: hafta içi 60 sn, hafta sonu 300 sn.
    let mut sim = Sim::start(
        Some(&dir),
        policy_without_breaks(r#","weekday_limit_secs":60,"weekend_limit_secs":300"#),
        friday(23, 57, 0),
    );
    sim.run(User::Busy, 90);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::DailyLimitReached);
    assert_eq!(
        (e.day_kind, e.weekday, e.limit_secs),
        (DayKind::Weekday, 5, 60)
    );

    sim.run(User::Busy, 150); // 00:01:00 Cumartesi
    let e = sim.eval();
    assert_eq!(
        (e.day_kind, e.weekday, e.limit_secs),
        (DayKind::Weekend, 6, 300)
    );
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert!((58..=61).contains(&e.used_secs), "{}", e.used_secs);
    assert!(
        sim.eval().degraded.is_empty(),
        "gece yarısı saat değişikliği değildir"
    );

    // Yeni günün kullanımı önceki güne, önceki günün kullanımı yeni güne geçmez.
    sim.flush();
    let fri = sim.store.load_day(LocalDate::parse("2026-12-25").unwrap());
    assert!((175..=181).contains(&(fri.active_ms / 1000)), "{fri:?}");
    assert_eq!(sim.store.count_events("DAY_ROLLOVER"), 1);

    // Uykuda geçen gece yarısı da yeni günü başlatır (Pazar; hafta sonu limiti).
    sim.sleep(24 * 3600);
    let e = sim.eval();
    assert_eq!((e.weekday, e.limit_secs, e.used_secs), (7, 300, 0));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn setting_the_clock_back_does_not_return_the_days_allowance() {
    let dir = temp_dir("clock");
    let mut sim = Sim::start(
        Some(&dir),
        policy(r#","weekday_limit_secs":60"#),
        friday(12, 0, 0),
    );
    sim.run(User::Busy, 80);
    assert_eq!(sim.eval().verdict, PolicyVerdict::DailyLimitReached);

    // Saat 1 gün geri: gün anahtarı korunur, hak geri gelmez, sonuç işaretlenir.
    sim.wall -= 86_400 * S;
    sim.run(User::Busy, 20);
    let e = sim.eval();
    assert_eq!(sim.status().day, "2026-12-25");
    assert_eq!(e.verdict, PolicyVerdict::DailyLimitReached);
    assert!(e.degraded.contains(&"CLOCK_ADJUSTED".to_owned()), "{e:?}");
    assert_eq!(
        enforcement_advice(&e, None),
        EnforcementAdvice::WithheldDegraded,
        "saat güvenilmezken kısıtlama önerilmez"
    );
    // Yeniden başlatma da değiştirmez: gün kaydı işaretli kalır.
    let mut sim = sim.restart(10);
    sim.run(User::Busy, 5);
    assert_eq!(sim.eval().verdict, PolicyVerdict::DailyLimitReached);

    // Saat 1 gün İLERİ alınırsa yeni gün başlar (bilinen sınır, ADR-0014);
    // gün işaretlenir ve sonuç güvenilmez sayılır.
    sim.wall += 2 * 86_400 * S;
    sim.run(User::Busy, 20);
    let e = sim.eval();
    assert_eq!(e.weekday, 6);
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert!(e.degraded.contains(&"CLOCK_ADJUSTED".to_owned()));
    sim.flush();
    assert!(sim.store.count_events("CLOCK_JUMP") >= 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn allowed_hours_follow_local_time_across_time_zone_and_dst_changes() {
    let mut sim = Sim::start(
        None,
        policy(r#","allowed_hours":{"weekday":[["16:00","20:00"]]}"#),
        friday(15, 59, 0),
    );
    sim.run(User::Busy, 30);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::OutsideAllowedHours);
    assert_eq!(
        (e.next_window_in_secs, e.next_window_start_min),
        (Some(30), Some(960))
    );
    assert_eq!(e.usable_now_secs, 0);
    let used_outside = e.used_secs;
    assert!(
        used_outside >= 25,
        "izin dışı kullanım yine sayılır: {used_outside}"
    );

    sim.run(User::Busy, 30); // 16:00:00
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert_eq!(e.window_ends_in_secs, Some(4 * 3600));

    // Saat dilimi UTC+3 → UTC+1: yerel saat 14:00 olur; aralık dışı.
    sim.offset = 60;
    sim.run(User::Busy, 1);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::OutsideAllowedHours);
    assert_eq!(e.local_minute, 14 * 60);
    assert_eq!(e.next_window_in_secs, Some(2 * 3600 - 1));
    assert!(e.degraded.contains(&"CLOCK_ADJUSTED".to_owned()));
    assert_eq!(sim.status().day, "2026-12-25");
    // Kullanım toplamı saat dilimi değişikliğinden etkilenmez.
    assert!((used_outside + 30..=used_outside + 32).contains(&e.used_secs));

    // Yaz saati benzeri +1 saat: 15:00.
    sim.offset = 120;
    sim.run(User::Busy, 1);
    let e = sim.eval();
    assert_eq!(e.local_minute, 15 * 60);
    assert_eq!(e.next_window_in_secs, Some(3600 - 2));

    // Geri: UTC+3, 16:00:02 → yeniden izinli.
    sim.offset = TR;
    sim.run(User::Busy, 1);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert_eq!(e.window_ends_in_secs, Some(4 * 3600 - 3));
    sim.flush();
    assert_eq!(sim.store.count_events("TIMEZONE_CHANGED"), 3);
    // Sonuç geçişleri kayda geçer: NONE→OUTSIDE, →ALLOWED, →OUTSIDE, →ALLOWED.
    assert_eq!(sim.store.count_events("POLICY_VERDICT"), 4);
}

#[test]
fn the_window_closing_changes_the_verdict_without_any_input() {
    let mut sim = Sim::start(
        None,
        policy(r#","allowed_hours":{"weekday":[["16:00","20:00"]]}"#),
        friday(19, 59, 30),
    );
    sim.run(User::Away, 20);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert_eq!((e.window_ends_in_secs, e.usable_now_secs), (Some(10), 10));
    sim.run(User::Away, 10);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::OutsideAllowedHours);
    // Cumartesi için saat kuralı yok: gece yarısı açılır.
    assert_eq!(
        (e.next_window_in_secs, e.next_window_start_min),
        (Some(4 * 3600), Some(0))
    );
}

#[test]
fn a_break_becomes_due_after_the_interval_and_frees_usage_when_it_ends() {
    let dir = temp_dir("break");
    let mut sim = Sim::start(Some(&dir), policy(""), friday(12, 0, 0));
    sim.run(User::Busy, 100);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    // Sonraki mola günlük haktan önce: belirleyici olan o.
    let next_break = sim.status().next_break_in_secs.unwrap();
    assert_eq!(e.usable_now_secs, next_break);
    assert!((78..=82).contains(&next_break), "{next_break}");

    sim.run(User::Busy, 85);
    let s = sim.status();
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::BreakTime);
    assert_eq!(s.next_break_in_secs, None);
    let left = s.break_remaining_secs.unwrap();
    assert!((50..=60).contains(&left), "{left}");
    assert_eq!(e.usable_now_secs, 0);
    assert!(e.remaining_secs > 0, "günlük hak bitmedi; yalnız mola");

    // Mola sırasında yeniden başlatma: geri sayım sıfırlanmaz, kesinti düşülür.
    let mut sim = sim.restart(20);
    let s = sim.status();
    assert_eq!(sim.eval().verdict, PolicyVerdict::BreakTime);
    let after = s.break_remaining_secs.unwrap();
    assert!(after <= left - 20, "{after} > {left} - 20");

    // Mola biter: kullanım yeniden izinli; kullanılabilir süre tam bir mola
    // aralığı ya da kalan günlük hak (hangisi küçükse).
    sim.run(User::Away, after + 2);
    let s = sim.status();
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert_eq!(s.break_phase, BreakPhase::BreakComplete);
    assert_eq!(s.next_break_in_secs, Some(180));
    assert_eq!(e.usable_now_secs, 180.min(e.remaining_secs));
    assert!(e.remaining_secs >= 600 - 200, "{}", e.remaining_secs);

    // Uzun kesinti molayı bitirir; günlük kullanım yine korunur.
    sim.run(User::Busy, 185);
    assert_eq!(sim.eval().verdict, PolicyVerdict::BreakTime);
    let used = sim.eval().used_secs;
    let sim = sim.restart(600);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert!(e.used_secs >= used - 1, "{} < {used}", e.used_secs);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn only_active_time_consumes_the_allowance() {
    let dir = temp_dir("active");
    let mut sim = Sim::start(
        Some(&dir),
        policy(r#","weekday_limit_secs":300"#),
        friday(12, 0, 0),
    );
    sim.run(User::Busy, 60);
    let base = sim.eval().used_secs;
    assert!((55..=60).contains(&base), "{base}");

    // Kilitli, uykuda, ölçüm hatası, helper yok: hiçbiri hakkı tüketmez.
    sim.run(User::Locked, 600);
    assert!(sim.eval().degraded.is_empty(), "kilit belirsizlik değildir");
    sim.sleep(3600);
    sim.run(User::ApiError, 600);
    assert_eq!(sim.eval().degraded, vec!["MEASUREMENT_UNKNOWN".to_owned()]);
    sim.run(User::NoHelper, 600);
    let e = sim.eval();
    assert_eq!(e.used_secs, base);
    assert_eq!(e.remaining_secs, 300 - base);
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert_eq!(e.degraded, vec!["MEASUREMENT_UNKNOWN".to_owned()]);

    // Boşta: yalnız eşik (60 sn) dolana kadarki süre aktif sayılır.
    sim.run(User::Busy, 4);
    let before = sim.eval().used_secs;
    sim.run(User::Away, 900);
    let e = sim.eval();
    assert!(
        e.used_secs <= before + 61,
        "{} > {before} + 61",
        e.used_secs
    );
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert!(e.degraded.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_policy_change_is_evaluated_against_the_usage_already_recorded() {
    let mut sim = Sim::start(
        None,
        policy(r#","weekday_limit_secs":120"#),
        friday(12, 0, 0),
    );
    sim.run(User::Busy, 130);
    assert_eq!(sim.eval().verdict, PolicyVerdict::DailyLimitReached);

    let stored = sim.policy.store.clone();
    let raise = |v: u32, extra: &str, stored: Option<&StoredPolicy>| {
        let r = resolve(&DevFileRead::Content(file(v, extra)), stored);
        assert_eq!(r.info.status, PolicyStatus::Ok, "{:?}", r.detail);
        r
    };
    // Limit yükseltilir: aynı kullanım, yeni hak.
    let r = raise(2, r#","weekday_limit_secs":300"#, stored.as_ref());
    sim.engine.set_policy(&r);
    sim.run(User::Away, 1);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert_eq!(e.limit_secs, 300);
    assert!(
        (168..=172).contains(&e.remaining_secs),
        "{}",
        e.remaining_secs
    );

    // Limit kullanımın altına indirilir: hemen dolmuş sayılır.
    let r2 = raise(3, r#","weekday_limit_secs":60"#, r.store.as_ref());
    sim.engine.set_policy(&r2);
    sim.run(User::Away, 1);
    assert_eq!(sim.eval().verdict, PolicyVerdict::DailyLimitReached);

    // Bozuk dosya: son geçerli politika sürer, sonuç işaretlenir.
    let bad = resolve(
        &DevFileRead::Content(file(4, r#","weekday_limit_secs":1"#)),
        r2.store.as_ref(),
    );
    assert_eq!(bad.info.status, PolicyStatus::InvalidKeptLast);
    sim.engine.set_policy(&bad);
    sim.run(User::Away, 1);
    let e = sim.eval();
    assert_eq!(e.limit_secs, 60);
    assert_eq!(
        e.degraded,
        vec![
            "STORAGE_NOT_PERSISTENT".to_owned(),
            "POLICY_FALLBACK".to_owned()
        ]
    );
    assert_eq!(
        enforcement_advice(&e, None),
        EnforcementAdvice::WithheldDegraded
    );
    sim.flush();
    assert_eq!(sim.store.count_events("LIMIT_REACHED"), 2);
}

#[test]
fn storage_problems_are_flagged_and_never_turn_into_a_restriction_request() {
    // Bellek içi depo: yeniden başlatmada sayaç kaybolabilir → işaretli.
    let mut sim = Sim::start(
        None,
        policy(r#","weekday_limit_secs":60"#),
        friday(12, 0, 0),
    );
    sim.run(User::Busy, 70);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::DailyLimitReached);
    assert_eq!(e.degraded, vec!["STORAGE_NOT_PERSISTENT".to_owned()]);
    assert_eq!(
        enforcement_advice(&e, None),
        EnforcementAdvice::WithheldDegraded
    );

    // Bozuk veritabanı kenara alınır: bugünün kaydı yoktur, kullanım izinlidir
    // (eksik sayım yönü) ve sonuç işaretlidir.
    let dir = temp_dir("corrupt");
    let mut sim = Sim::start(
        Some(&dir),
        policy(r#","weekday_limit_secs":60"#),
        friday(12, 0, 0),
    );
    sim.run(User::Busy, 70);
    assert_eq!(sim.eval().verdict, PolicyVerdict::DailyLimitReached);
    assert!(sim.eval().degraded.is_empty());
    sim.flush();
    let (wall, pol) = (sim.wall, sim.policy.clone());
    drop(sim);
    std::fs::write(dir.join(DB_FILE_NAME), b"not a sqlite database, sorry....").unwrap();
    let _ = std::fs::remove_file(dir.join(format!("{DB_FILE_NAME}-wal")));
    let _ = std::fs::remove_file(dir.join(format!("{DB_FILE_NAME}-shm")));
    let mut sim = Sim::start(Some(&dir), pol, wall + S);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::Allowed);
    assert!(
        e.degraded.contains(&"STORAGE_RECOVERED".to_owned()),
        "{e:?}"
    );
    sim.run(User::Busy, 70);
    let e = sim.eval();
    assert_eq!(e.verdict, PolicyVerdict::DailyLimitReached);
    assert_eq!(
        enforcement_advice(&e, None),
        EnforcementAdvice::WithheldDegraded
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_schedule_is_stored_without_a_schema_change_and_old_records_still_load() {
    assert_eq!(SCHEMA_VERSION, 1, "P1.F yeni geçiş eklemez");
    assert_eq!(COMPATIBLE_SCHEMA_VERSION, 2);
    let dir = temp_dir("store");
    let mut store = Store::open(Some(&dir), "p", FRIDAY_UTC);
    assert_eq!(store.info().schema_version, 1);

    // P1.C kaydı (çizelgesiz) aynı biçimde yazılır ve okunur.
    let plain = policy("");
    store
        .save_policy(plain.store.as_ref().unwrap(), FRIDAY_UTC)
        .unwrap();
    assert_eq!(store.load_policy(), plain.store);

    let rich = policy(
        r#","weekday_limit_secs":3600,"allowed_hours":{"weekend":[["09:00","22:00"]]},
           "schedule":{"mon":{"limit_secs":1800,"allowed_hours":[]}}"#,
    );
    store
        .save_policy(rich.store.as_ref().unwrap(), FRIDAY_UTC)
        .unwrap();
    drop(store);
    let store = Store::open(Some(&dir), "p2", FRIDAY_UTC);
    assert_eq!(store.load_policy(), rich.store);
    drop(store);

    let conn = rusqlite::Connection::open(dir.join(DB_FILE_NAME)).unwrap();
    let version: u32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 1);
    let mut tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    tables.sort();
    assert_eq!(
        tables,
        [
            "break_state",
            "daily_usage",
            "lifecycle_events",
            "policy_state",
            "usage_segments"
        ]
    );
    // Elle bozulmuş kayıt yok sayılır (varsayılana düşülür; kısıtlama yok).
    conn.execute(
        "UPDATE policy_state SET policy_json = replace(policy_json, '\"limit_secs\":1800', '\"limit_secs\":5')",
        [],
    )
    .unwrap();
    drop(conn);
    let store = Store::open(Some(&dir), "p3", FRIDAY_UTC);
    assert_eq!(store.load_policy(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_status_with_the_largest_evaluation_fits_the_ipc_message_limit() {
    let day = r#"{"limit_secs":86400,"allowed_hours":[["00:00","05:59"],["06:00","11:59"],["12:00","17:59"],["18:00","23:59"]]}"#;
    let all: Vec<String> = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
        .iter()
        .map(|n| format!("\"{n}\":{day}"))
        .collect();
    let mut sim = Sim::start(
        None,
        policy(&format!(",\"schedule\":{{{}}}", all.join(","))),
        friday(23, 59, 30),
    );
    sim.offset = 60;
    sim.run(User::NoHelper, 5);
    let mut s = sim.status();
    assert_eq!(s.evaluation.as_ref().unwrap().degraded.len(), 3);
    s.measurement.unknown_reason = Some("X".repeat(64));
    let bytes = ipc_protocol::Response::ok("m-1", ipc_protocol::Payload::ScreenTime(Box::new(s)))
        .to_bytes();
    assert!(bytes.len() < 2048, "{}", bytes.len());
}
