//! P1.E.2 senaryoları (görev listesi 1–20) — benzetimli saatle.
//!
//! Gerçek Windows süreci, servisi, saati veya ekranı yoktur; bu testler
//! Windows kabulü değildir. Windows'a özgü davranışlar (gerçek uyku, yeniden
//! başlatma, boot kimliği, ekran) NOT RUN'dır.

use restriction::persist::PersistedState;
use restriction::*;
use std::cell::Cell;

const T0_WALL: u64 = 1_800_000_000_000;
const T0_MONO: u64 = 50_000;

/// Benzetimli saat: duvar saati, monoton saat ve çalışma dönemi ayrı ayrı
/// oynatılabilir.
struct SimClock {
    wall: Cell<u64>,
    mono: Cell<u64>,
    epoch: Cell<u64>,
    resumed: Cell<bool>,
    wall_missing: Cell<bool>,
    mono_missing: Cell<bool>,
    epoch_missing: Cell<bool>,
}

impl SimClock {
    fn new() -> Self {
        SimClock {
            wall: Cell::new(T0_WALL),
            mono: Cell::new(T0_MONO),
            epoch: Cell::new(1),
            resumed: Cell::new(false),
            wall_missing: Cell::new(false),
            mono_missing: Cell::new(false),
            epoch_missing: Cell::new(false),
        }
    }

    /// Normal akış: iki saat birlikte ilerler.
    fn run(&self, secs: u64) {
        self.wall.set(self.wall.get() + secs * 1000);
        self.mono.set(self.mono.get() + secs * 1000);
    }

    /// Yalnız duvar saati değişir (saat ayarı).
    fn jump_wall(&self, secs: i64) {
        let w = self.wall.get() as i64 + secs * 1000;
        self.wall.set(w as u64);
    }

    /// Yeni çalışma dönemi: monoton saat sıfıra yakın bir değerden başlar.
    fn new_epoch(&self, downtime_secs: u64) {
        self.epoch.set(self.epoch.get() + 1);
        self.mono.set(3_000);
        self.wall.set(self.wall.get() + downtime_secs * 1000);
    }
}

impl TimeSource for SimClock {
    fn sample(&self) -> TimeSample {
        TimeSample {
            wall_ms: (!self.wall_missing.get()).then(|| self.wall.get()),
            mono_ms: (!self.mono_missing.get()).then(|| self.mono.get()),
            epoch: (!self.epoch_missing.get()).then(|| ClockEpoch(self.epoch.get())),
            resumed_from_suspend: self.resumed.replace(false),
        }
    }
}

fn req(id: u64, secs: Option<i64>) -> ApplyRequest {
    ApplyRequest {
        reason: RestrictionReason::DevFile,
        request_id: id,
        duration_secs: secs,
    }
}

fn restricted(m: &RestrictionMachine) -> &Restricted {
    match m.state() {
        RestrictionState::Restricted(r) => r,
        RestrictionState::Free => panic!("kısıtlama bekleniyordu"),
    }
}

fn remaining(m: &RestrictionMachine, c: &SimClock) -> u64 {
    match m.snapshot(&c.sample()).state {
        SnapshotState::Restricted { remaining_ms, .. } => remaining_ms,
        SnapshotState::Free => panic!("kısıtlama bekleniyordu"),
    }
}

fn released(t: &RestrictionTransition) -> ReleaseReason {
    match t.outcome {
        TransitionOutcome::Released(r) => r,
        other => panic!("serbest bırakma bekleniyordu: {other:?}"),
    }
}

/// Saniyede bir ilerletir; ilk serbest bırakmada geçen saniyeyi ve nedeni verir.
fn run_until_released(
    m: &mut RestrictionMachine,
    c: &SimClock,
    max_secs: u64,
) -> (u64, ReleaseReason) {
    for s in 1..=max_secs {
        c.run(1);
        let t = m.tick_from(c);
        if let TransitionOutcome::Released(r) = t.outcome {
            assert!(t.state_changed && t.persist);
            assert!(matches!(t.events[..], [RestrictionEvent::Released { .. }]));
            return (s, r);
        }
        assert_eq!(t.outcome, TransitionOutcome::Continued);
    }
    panic!("{max_secs} sn içinde serbest bırakılmadı");
}

fn applied(c: &SimClock, secs: Option<i64>) -> RestrictionMachine {
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    let t = m.apply_from(&req(1, secs), c);
    assert_eq!(t.outcome, TransitionOutcome::Applied, "{t:?}");
    m
}

fn restore(c: &SimClock, json: &str) -> (RestrictionMachine, RestrictionTransition) {
    RestrictionMachine::restore(RestrictionPolicy::DEFAULT, Some(json), &c.sample())
}

/// Dönemler arası devamı **açıkça** seçen politika (varsayılan değildir).
fn resuming() -> RestrictionPolicy {
    RestrictionPolicy::new(600, 1800, 60_000, true).unwrap()
}

fn restore_resuming(c: &SimClock, json: &str) -> (RestrictionMachine, RestrictionTransition) {
    RestrictionMachine::restore(resuming(), Some(json), &c.sample())
}

#[test]
fn s01_default_is_ten_minutes_and_s04_expires_normally() {
    let c = SimClock::new();
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    let t = m.apply_from(&req(7, None), &c);
    assert_eq!(t.outcome, TransitionOutcome::Applied);
    assert!(t.state_changed && t.persist);
    assert_eq!(
        t.events,
        vec![RestrictionEvent::Applied {
            reason: RestrictionReason::DevFile,
            request_id: 7,
            requested_secs: 600,
            hard_deadline_wall_ms: T0_WALL + 600_000,
        }]
    );
    assert_eq!(remaining(&m, &c), 600_000);

    // Kalan süre her saniye azalır; 599. saniyede hâlâ kısıtlı.
    let mut last = 600_000;
    for _ in 0..599 {
        c.run(1);
        assert_eq!(m.tick_from(&c).outcome, TransitionOutcome::Continued);
        let r = remaining(&m, &c);
        assert!(r < last);
        last = r;
    }
    assert_eq!(last, 1_000);
    c.run(1);
    assert_eq!(released(&m.tick_from(&c)), ReleaseReason::Expired);
    assert!(!m.is_restricted());
    assert_eq!(
        m.snapshot(&c.sample()).last_release,
        Some(ReleaseReason::Expired)
    );
    assert!(!ReleaseReason::Expired.is_fail_open());
}

#[test]
fn s02_exactly_thirty_minutes_is_accepted() {
    let c = SimClock::new();
    let mut m = applied(&c, Some(1800));
    assert_eq!(restricted(&m).requested_secs(), 1800);
    assert_eq!(restricted(&m).hard_deadline_wall_ms(), T0_WALL + 1_800_000);
    assert_eq!(
        run_until_released(&mut m, &c, 2000),
        (1800, ReleaseReason::Expired)
    );
}

#[test]
fn s03_longer_zero_negative_and_overflowing_durations_are_rejected() {
    let c = SimClock::new();
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    for (secs, why) in [
        (1801, RejectReason::DurationAboveMaximum),
        (i64::MAX, RejectReason::DurationAboveMaximum),
        (0, RejectReason::DurationNotPositive),
        (-1, RejectReason::DurationNotPositive),
        (i64::MIN, RejectReason::DurationNotPositive),
    ] {
        let t = m.apply_from(&req(1, Some(secs)), &c);
        assert_eq!(t.outcome, TransitionOutcome::ApplyRejected(why), "{secs}");
        assert!(!t.state_changed && !t.persist);
        assert_eq!(
            t.events,
            vec![RestrictionEvent::ApplyRejected {
                reason: why,
                request_id: 1
            }]
        );
        assert!(!m.is_restricted(), "geçersiz istek kısıtlama başlatmamalı");
    }
    // İstek kısaltılmaz: 1801 → 1800 olarak uygulanmaz.
    assert_eq!(*m.state(), RestrictionState::Free);

    // Politika mutlak sınırı yükseltemez; daha sıkı sınır geçerlidir.
    assert_eq!(
        RestrictionPolicy::new(600, 1801, 60_000, true),
        Err(PolicyError::MaxAboveAbsoluteLimit)
    );
    assert_eq!(
        RestrictionPolicy::new(0, 600, 60_000, true),
        Err(PolicyError::DefaultNotPositive)
    );
    assert_eq!(
        RestrictionPolicy::new(601, 600, 60_000, true),
        Err(PolicyError::DefaultAboveMax)
    );
    let strict = RestrictionPolicy::new(60, 120, 60_000, true).unwrap();
    let mut m = RestrictionMachine::new(strict);
    assert_eq!(
        m.apply_from(&req(1, Some(121)), &c).outcome,
        TransitionOutcome::ApplyRejected(RejectReason::DurationAboveMaximum)
    );
    assert_eq!(
        m.apply_from(&req(1, None), &c).outcome,
        TransitionOutcome::Applied
    );
    assert_eq!(restricted(&m).requested_secs(), 60);
}

#[test]
fn s05_repeated_request_is_idempotent_and_s18_nothing_extends_the_limit() {
    let c = SimClock::new();
    let mut m = applied(&c, None);
    let deadline = restricted(&m).hard_deadline_wall_ms();
    c.run(300);
    assert_eq!(m.tick_from(&c).outcome, TransitionOutcome::Continued);

    // Aynı istek: değişiklik yok, olay yok, kayıt yok.
    let t = m.apply_from(&req(1, None), &c);
    assert_eq!(t.outcome, TransitionOutcome::AlreadyApplied);
    assert!(t.events.is_empty() && !t.state_changed && !t.persist);
    // Aynı kimlikle daha uzun süre de uzatmaz.
    assert_eq!(
        m.apply_from(&req(1, Some(1800)), &c).outcome,
        TransitionOutcome::AlreadyApplied
    );
    // Başka geçerli istek: reddedilir, süren kısıtlama aynen kalır.
    let t = m.apply_from(&req(2, Some(1800)), &c);
    assert_eq!(
        t.outcome,
        TransitionOutcome::ApplyRejected(RejectReason::AlreadyRestricted)
    );
    assert!(!t.state_changed);
    // Oturum değişikliği durumu değiştirmez.
    let t = m.session_changed(Some(1), Some(2));
    assert_eq!(t.outcome, TransitionOutcome::Continued);
    assert_eq!(
        t.events,
        vec![RestrictionEvent::SessionChanged {
            from: Some(1),
            to: Some(2)
        }]
    );

    let r = restricted(&m);
    assert_eq!(
        r.hard_deadline_wall_ms(),
        deadline,
        "son tarih ileri taşınamaz"
    );
    assert_eq!(r.requested_secs(), 600);
    assert_eq!(r.consumed_ms(), 300_000);
    // İlk uygulamadan tam 600 sn sonra biter.
    assert_eq!(
        run_until_released(&mut m, &c, 1000),
        (300, ReleaseReason::Expired)
    );

    // Sürerken geçersiz istek: fail-open.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    let t = m.apply_from(&req(3, Some(5000)), &c);
    assert_eq!(released(&t), ReleaseReason::InvalidRequest);
    assert!(matches!(
        t.events[..],
        [
            RestrictionEvent::ApplyRejected {
                reason: RejectReason::DurationAboveMaximum,
                ..
            },
            RestrictionEvent::Released {
                reason: ReleaseReason::InvalidRequest,
                ..
            }
        ]
    ));
    assert!(!m.is_restricted());
}

#[test]
fn s06_wall_clock_thirty_seconds_ahead_continues_and_only_shortens() {
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    let deadline = restricted(&m).hard_deadline_wall_ms();
    c.jump_wall(30);
    c.run(1);
    assert_eq!(m.tick_from(&c).outcome, TransitionOutcome::Continued);
    assert_eq!(restricted(&m).hard_deadline_wall_ms(), deadline);
    // Tüketim monoton saatle: 101 sn. Kalan, son tarihe göre 30 sn kısaldı.
    assert_eq!(restricted(&m).consumed_ms(), 101_000);
    assert_eq!(remaining(&m, &c), 600_000 - 131_000);
    // Monoton 570. saniyede duvar saati son tarihe ulaşır.
    let (secs, why) = run_until_released(&mut m, &c, 1000);
    assert_eq!((101 + secs, why), (570, ReleaseReason::HardDeadlineReached));
}

/// OBS-015 (`windows-p1e5b` 48262063159): son tarih `uygulama anı + süre`dir;
/// tüketim monoton saatle, son tarih duvar saatiyle ölçülür. İki saat aynı ana
/// 1 ms farkla ulaşırsa (ms'ye yuvarlama) süre **tam vaktinde** biter, ama
/// neden `expired` yerine `hard_deadline` olur. Zamanlama doğrudur; yalnız
/// etiket farklıdır.
#[test]
fn s06b_a_mono_clock_one_ms_behind_at_the_deadline_releases_as_hard_deadline() {
    let c = SimClock::new();
    let mut m = applied(&c, Some(40));
    c.run(39);
    assert_eq!(m.tick_from(&c).outcome, TransitionOutcome::Continued);
    // Son adım: duvar saati 1000 ms, monoton saat 999 ms ilerledi.
    c.wall.set(c.wall.get() + 1000);
    c.mono.set(c.mono.get() + 999);
    assert_eq!(c.wall.get(), restricted(&m).hard_deadline_wall_ms());
    let t = m.tick_from(&c);
    assert_eq!(released(&t), ReleaseReason::HardDeadlineReached);
    assert!(!m.is_restricted());

    // Aynı anda iki koşul da sağlanırsa neden `expired` olur.
    let c = SimClock::new();
    let mut m = applied(&c, Some(40));
    c.run(40);
    assert_eq!(released(&m.tick_from(&c)), ReleaseReason::Expired);
}

#[test]
fn s07_wall_clock_sixty_one_seconds_ahead_releases() {
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    c.jump_wall(61);
    c.run(1);
    assert_eq!(released(&m.tick_from(&c)), ReleaseReason::ClockChanged);
    assert!(ReleaseReason::ClockChanged.is_fail_open());

    // Tam eşikte (60 sn) sürer: eşik aşılmadı.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    c.jump_wall(60);
    c.run(1);
    assert_eq!(m.tick_from(&c).outcome, TransitionOutcome::Continued);
}

#[test]
fn s08_wall_clock_sixty_one_seconds_back_releases() {
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(200);
    m.tick_from(&c);
    c.jump_wall(-61);
    c.run(1);
    assert_eq!(released(&m.tick_from(&c)), ReleaseReason::ClockChanged);

    // 30 sn geri: sürer, ama tüketim monoton saatle devam eder (uzamaz).
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(200);
    m.tick_from(&c);
    c.jump_wall(-30);
    c.run(1);
    assert_eq!(m.tick_from(&c).outcome, TransitionOutcome::Continued);
    assert_eq!(restricted(&m).consumed_ms(), 201_000);
    assert_eq!(
        run_until_released(&mut m, &c, 1000),
        (399, ReleaseReason::Expired)
    );
}

#[test]
fn s09_sleep_and_wake_never_extend() {
    // Uyku bildirimi var, monoton saat uykuda durdu: uyku süresi düşülür.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    c.jump_wall(120);
    c.resumed.set(true);
    c.run(1);
    assert_eq!(m.tick_from(&c).outcome, TransitionOutcome::Continued);
    assert_eq!(restricted(&m).consumed_ms(), 100_000 + 121_000);
    assert_eq!(remaining(&m, &c), 600_000 - 221_000);

    // Monoton saat uykuda da ilerlediyse süre bir kez düşülür (toplanmaz).
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    c.resumed.set(true);
    c.run(120);
    assert_eq!(m.tick_from(&c).outcome, TransitionOutcome::Continued);
    assert_eq!(restricted(&m).consumed_ms(), 220_000);

    // Uyku kalan süreden uzunsa uyanınca serbest.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    c.jump_wall(3600);
    c.resumed.set(true);
    c.run(1);
    assert_eq!(released(&m.tick_from(&c)), ReleaseReason::Expired);

    // Uyku bildirimi yoksa büyük sapma saat değişikliği sayılır (fail-open).
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    c.jump_wall(120);
    c.run(1);
    assert_eq!(released(&m.tick_from(&c)), ReleaseReason::ClockChanged);

    // Uyku bildirimi saatin geri alınmasını örtemez.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(200);
    m.tick_from(&c);
    c.jump_wall(-90);
    c.resumed.set(true);
    c.run(1);
    assert_eq!(released(&m.tick_from(&c)), ReleaseReason::ClockChanged);
}

#[test]
fn s10_agent_process_restart_resumes_without_gaining_time() {
    // Monoton saat süreç ömrüne bağlıysa süreç yeniden başlayınca dönem değişir.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    let json = m.to_json();
    let before = remaining(&m, &c);
    c.new_epoch(5);
    let (m2, t) = restore_resuming(&c, &json);
    assert_eq!(t.outcome, TransitionOutcome::Continued);
    assert!(t.persist);
    assert_eq!(
        t.events,
        vec![RestrictionEvent::Resumed {
            epoch_changed: true,
            charged_downtime_ms: 5_000,
            remaining_ms: before - 5_000,
        }]
    );
    let r = restricted(&m2);
    assert_eq!(r.hard_deadline_wall_ms(), T0_WALL + 600_000);
    assert_eq!(r.consumed_ms(), 105_000);
    assert_eq!(r.epoch(), ClockEpoch(2));

    // Monoton saat sistem açılışına bağlıysa dönem aynıdır: süre monotonla sürer.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    let json = m.to_json();
    c.run(5);
    let (m2, t) = restore(&c, &json);
    assert!(matches!(
        t.events[..],
        [RestrictionEvent::Resumed {
            epoch_changed: false,
            charged_downtime_ms: 0,
            ..
        }]
    ));
    assert_eq!(restricted(&m2).consumed_ms(), 105_000);

    // Kayıt yoksa veya kayıt serbestse: Free, olay yok.
    let (m3, t) = RestrictionMachine::restore(RestrictionPolicy::DEFAULT, None, &c.sample());
    assert_eq!(t.outcome, TransitionOutcome::Unchanged);
    assert!(!m3.is_restricted());
    let free = RestrictionMachine::new(RestrictionPolicy::DEFAULT).to_json();
    let (m4, t) = restore(&c, &free);
    assert_eq!(t.outcome, TransitionOutcome::Unchanged);
    assert!(!m4.is_restricted() && t.events.is_empty());
}

#[test]
fn s11_windows_reboot_simulation_does_not_reuse_the_old_monotonic_clock() {
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(200);
    m.tick_from(&c);
    let json = m.to_json();
    let last_mono = c.mono.get();

    // Yeniden başlatma: monoton saat sıfırlanır (öncekinden KÜÇÜK), 90 sn geçer.
    c.new_epoch(90);
    assert!(c.mono.get() < last_mono);
    let (mut m2, t) = restore_resuming(&c, &json);
    assert_eq!(t.outcome, TransitionOutcome::Continued, "{t:?}");
    assert_eq!(restricted(&m2).consumed_ms(), 290_000);
    // Sıfırlanmış saat önceki dönemin devamı sayılmadı; kalan 310 sn.
    assert_eq!(
        run_until_released(&mut m2, &c, 1000),
        (310, ReleaseReason::Expired)
    );

    // Yeniden başlatma son tarihten sonra bittiyse kısıtlama geri gelmez.
    let c2 = SimClock::new();
    let mut m = applied(&c2, None);
    c2.run(200);
    m.tick_from(&c2);
    let json = m.to_json();
    c2.new_epoch(401);
    let (m3, t) = restore_resuming(&c2, &json);
    assert!(!m3.is_restricted());
    assert_eq!(released(&t), ReleaseReason::Expired);
    assert!(
        !t.state_changed,
        "yeniden yüklemede kısıtlama hiç etkinleşmedi"
    );

    // Sıkı politika: dönem değişince her zaman serbest.
    let strict = RestrictionPolicy::new(600, 1800, 60_000, false).unwrap();
    let c3 = SimClock::new();
    let mut m = RestrictionMachine::new(strict);
    m.apply_from(&req(1, None), &c3);
    c3.run(10);
    m.tick_from(&c3);
    let json = m.to_json();
    c3.new_epoch(1);
    let (m4, t) = RestrictionMachine::restore(strict, Some(&json), &c3.sample());
    assert_eq!(released(&t), ReleaseReason::EpochChanged);
    assert!(!m4.is_restricted());
}

#[test]
fn s12_wall_clock_before_the_start_releases() {
    // Çalışırken: sapma eşiğin altında olsa bile başlangıçtan önce → serbest.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(10);
    m.tick_from(&c);
    c.jump_wall(-30);
    c.run(1);
    assert_eq!(released(&m.tick_from(&c)), ReleaseReason::ClockBackwards);

    // Yeniden başlatmada: duvar saati başlangıçtan önce.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    let json = m.to_json();
    c.new_epoch(0);
    c.jump_wall(-500);
    let (m2, t) = restore(&c, &json);
    assert_eq!(released(&t), ReleaseReason::ClockBackwards);
    assert!(!m2.is_restricted());

    // Yeniden başlatmada: başlangıçtan sonra ama son gözlemden önce.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    let json = m.to_json();
    c.new_epoch(0);
    c.jump_wall(-40);
    let (_, t) = restore_resuming(&c, &json);
    assert_eq!(released(&t), ReleaseReason::ClockBackwards);
}

#[test]
fn s13_absolute_deadline_is_never_passed() {
    // Çalışırken: küçük ileri sapmalar birikse de son tarihte biter.
    let c = SimClock::new();
    let mut m = applied(&c, Some(120));
    let deadline = restricted(&m).hard_deadline_wall_ms();
    let mut why = None;
    for _ in 0..200 {
        c.jump_wall(20);
        c.run(1);
        if let TransitionOutcome::Released(r) = m.tick_from(&c).outcome {
            why = Some(r);
            break;
        }
        assert!(c.wall.get() < deadline, "son tarih geçildi");
    }
    assert_eq!(why, Some(ReleaseReason::HardDeadlineReached));

    // Yeniden yüklemede: tam son tarihte ve sonrasında kısıtlama yok.
    for late in [500, 501, 100_000] {
        let c = SimClock::new();
        let mut m = applied(&c, None);
        c.run(100);
        m.tick_from(&c);
        let json = m.to_json();
        c.new_epoch(late);
        let (m2, t) = restore_resuming(&c, &json);
        assert!(!m2.is_restricted(), "{late}");
        assert!(matches!(
            released(&t),
            ReleaseReason::Expired | ReleaseReason::HardDeadlineReached
        ));
    }
}

/// Geçerli bir kaydı alan düzeyinde değiştirir.
fn tampered(json: &str, f: impl FnOnce(&mut PersistedRestriction)) -> String {
    let mut state: PersistedState = serde_json::from_str(json).unwrap();
    f(state.restriction.as_mut().unwrap());
    state.to_json()
}

#[test]
fn s14_corrupt_or_inconsistent_persisted_state_fails_open() {
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    let json = m.to_json();
    c.run(1);

    for bad in ["", "{", "not json", "null", "42", &json[..json.len() / 2]] {
        let (m2, t) = restore(&c, bad);
        assert!(!m2.is_restricted(), "{bad}");
        assert_eq!(released(&t), ReleaseReason::InvalidSerializedState, "{bad}");
        assert!(t.persist, "bozuk kayıt temiz kayıtla değiştirilmeli");
        assert_eq!(
            m2.snapshot(&c.sample()).last_release,
            Some(ReleaseReason::InvalidSerializedState)
        );
    }

    // Bilinmeyen alan (ör. süre uzatma girişimi) kaydı geçersiz kılar.
    let extra = json.replacen("{\"reason\"", "{\"extend_secs\":9999,\"reason\"", 1);
    assert_ne!(extra, json);
    assert_eq!(
        released(&restore(&c, &extra).1),
        ReleaseReason::InvalidSerializedState
    );

    // Bilinmeyen durum sürümü.
    let v2 = json.replacen("\"version\":1", "\"version\":2", 1);
    let (m2, t) = restore(&c, &v2);
    assert_eq!(released(&t), ReleaseReason::UnknownStateVersion);
    assert!(!m2.is_restricted());

    // Kendi içinde tutarsız kayıtlar.
    type Tamper = fn(&mut PersistedRestriction);
    let cases: [(&str, Tamper); 8] = [
        ("son tarih ileri taşındı", |r| {
            r.hard_deadline_wall_ms += 1
        }),
        ("son tarih çok ileri", |r| {
            r.hard_deadline_wall_ms += 86_400_000
        }),
        ("istenen süre sınırın üstünde", |r| {
            r.requested_secs = 3600;
            r.hard_deadline_wall_ms = r.applied_wall_ms + 3_600_000;
        }),
        ("istenen süre sıfır", |r| {
            r.requested_secs = 0;
            r.hard_deadline_wall_ms = r.applied_wall_ms;
        }),
        ("tüketim istenenden büyük", |r| r.consumed_ms = 600_000),
        ("son gözlem başlangıçtan önce", |r| {
            r.last_wall_ms = r.applied_wall_ms - 1
        }),
        ("son gözlem son tarihten sonra", |r| {
            r.last_wall_ms = r.hard_deadline_wall_ms
        }),
        ("başlangıç taşıyor", |r| r.applied_wall_ms = u64::MAX),
    ];
    for (what, f) in cases {
        let (m2, t) = restore(&c, &tampered(&json, f));
        assert!(!m2.is_restricted(), "{what}");
        assert_eq!(released(&t), ReleaseReason::InconsistentState, "{what}");
        assert!(ReleaseReason::InconsistentState.is_fail_open());
    }
}

#[test]
fn s15_missing_time_field_fails_open() {
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    let json = m.to_json();
    c.run(1);

    // Kayıtta zaman alanı eksik.
    for field in [
        "applied_wall_ms",
        "hard_deadline_wall_ms",
        "last_wall_ms",
        "last_mono_ms",
        "epoch",
        "consumed_ms",
    ] {
        let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
        v["restriction"]
            .as_object_mut()
            .unwrap()
            .remove(field)
            .unwrap();
        let (m2, t) = restore(&c, &v.to_string());
        assert!(!m2.is_restricted(), "{field}");
        assert_eq!(
            released(&t),
            ReleaseReason::InvalidSerializedState,
            "{field}"
        );
    }
    // Zaman alanı null veya yanlış türde.
    for (field, value) in [
        ("last_wall_ms", serde_json::Value::Null),
        ("epoch", serde_json::json!("1")),
        ("applied_wall_ms", serde_json::json!(-5)),
        ("last_mono_ms", serde_json::json!(1.5)),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
        v["restriction"][field] = value;
        let (_, t) = restore(&c, &v.to_string());
        assert_eq!(
            released(&t),
            ReleaseReason::InvalidSerializedState,
            "{field}"
        );
    }
}

#[test]
fn s16_counter_overflow_is_handled_without_panic() {
    // Son tarih hesabı taşarsa kısıtlama hiç başlamaz.
    let c = SimClock::new();
    c.wall.set(u64::MAX - 1_000);
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    assert_eq!(
        m.apply_from(&req(1, None), &c).outcome,
        TransitionOutcome::ApplyRejected(RejectReason::DurationOverflow)
    );
    assert!(!m.is_restricted());

    // Tüketim sayacı taşarsa serbest bırakılır. Taşma ancak uyku süresi
    // düşüldükten sonra (tüketim > monoton geçen süre) mümkündür; sapma
    // denetimine takılmaması için geniş eşikli politika kullanılır.
    let wide = RestrictionPolicy::new(600, 1800, 200_000, true).unwrap();
    let c = SimClock::new();
    c.wall.set(0);
    c.mono.set(0);
    let mut m = RestrictionMachine::new(wide);
    assert_eq!(
        m.apply_from(&req(1, None), &c).outcome,
        TransitionOutcome::Applied
    );
    c.run(5);
    m.tick_from(&c);
    c.jump_wall(100);
    c.resumed.set(true);
    c.run(1);
    assert_eq!(m.tick_from(&c).outcome, TransitionOutcome::Continued);
    assert_eq!(restricted(&m).consumed_ms(), 106_000);
    c.wall.set(u64::MAX);
    c.mono.set(u64::MAX);
    c.resumed.set(true);
    assert_eq!(released(&m.tick_from(&c)), ReleaseReason::CounterOverflow);
    assert!(!m.is_restricted());

    // Uç değerlerde panik yok: her örnek ya sürdürür ya serbest bırakır.
    for (wall, mono) in [(0, 0), (u64::MAX, 0), (0, u64::MAX), (u64::MAX, u64::MAX)] {
        for resumed in [false, true] {
            let c = SimClock::new();
            let mut m = applied(&c, None);
            c.wall.set(wall);
            c.mono.set(mono);
            c.resumed.set(resumed);
            let t = m.tick_from(&c);
            assert!(
                matches!(t.outcome, TransitionOutcome::Released(_)),
                "{wall} {mono}"
            );
            assert!(!m.is_restricted());
        }
    }
}

#[test]
fn s17_free_to_free_is_a_quiet_no_op() {
    let c = SimClock::new();
    let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    for why in [
        ExternalRelease::Admin,
        ExternalRelease::Uninstall,
        ExternalRelease::StorageRecovered,
        ExternalRelease::InternalError,
    ] {
        let t = m.release(why);
        assert_eq!(t.outcome, TransitionOutcome::NotRestricted);
        assert!(t.events.is_empty() && !t.state_changed && !t.persist);
    }
    let t = m.tick_from(&c);
    assert_eq!(t.outcome, TransitionOutcome::Unchanged);
    assert!(t.events.is_empty());
    assert_eq!(
        m.session_changed(Some(1), Some(2)).outcome,
        TransitionOutcome::Unchanged
    );
    assert_eq!(m.snapshot(&c.sample()).state, SnapshotState::Free);
    assert_eq!(m.snapshot(&c.sample()).last_release, None);

    // Dış serbest bırakmalar kısıtlıyken nedenleriyle görünür.
    for (why, reason) in [
        (ExternalRelease::Admin, ReleaseReason::AdminRelease),
        (ExternalRelease::Uninstall, ReleaseReason::Uninstall),
        (
            ExternalRelease::StorageRecovered,
            ReleaseReason::StorageRecovered,
        ),
        (ExternalRelease::InternalError, ReleaseReason::InternalError),
    ] {
        let mut m = applied(&c, None);
        let t = m.release(why);
        assert_eq!(released(&t), reason);
        assert!(t.state_changed && t.persist);
        assert!(!m.is_restricted());
        // İkinci serbest bırakma etkisizdir.
        assert_eq!(m.release(why).outcome, TransitionOutcome::NotRestricted);
    }
}

#[test]
fn s19_epoch_change_while_running() {
    // Açıkça seçilen devam politikası: duvar saati kanıtıyla sürer, aradaki süre düşülür.
    let c = SimClock::new();
    let mut m = RestrictionMachine::new(resuming());
    assert_eq!(
        m.apply_from(&req(1, None), &c).outcome,
        TransitionOutcome::Applied
    );
    c.run(100);
    m.tick_from(&c);
    c.new_epoch(7);
    let t = m.tick_from(&c);
    assert_eq!(t.outcome, TransitionOutcome::Continued);
    assert!(t.persist);
    assert!(matches!(
        t.events[..],
        [RestrictionEvent::Resumed {
            epoch_changed: true,
            charged_downtime_ms: 7_000,
            ..
        }]
    ));
    assert_eq!(restricted(&m).consumed_ms(), 107_000);
    assert_eq!(restricted(&m).epoch(), ClockEpoch(2));

    // Aynı dönemde monoton saat geri giderse (sıfırlanmış saat) serbest.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    c.mono.set(10);
    c.wall.set(c.wall.get() + 1000);
    assert_eq!(
        released(&m.tick_from(&c)),
        ReleaseReason::MonotonicRegressed
    );

    // Sıkı politika: dönem değişimi serbest bırakır.
    let strict = RestrictionPolicy::new(600, 1800, 60_000, false).unwrap();
    let c = SimClock::new();
    let mut m = RestrictionMachine::new(strict);
    m.apply_from(&req(1, None), &c);
    c.new_epoch(1);
    assert_eq!(released(&m.tick_from(&c)), ReleaseReason::EpochChanged);
}

#[test]
fn s19_default_policy_releases_on_every_epoch_change() {
    // Karar (ADR-0016 §14): varsayılan politikada dönem değişimi kısıtlamayı kaldırır.
    assert!(!RestrictionPolicy::DEFAULT.resume_across_epoch());
    assert!(!RestrictionPolicy::default().resume_across_epoch());
    assert!(ReleaseReason::EpochChanged.is_fail_open());
    assert_eq!(ReleaseReason::EpochChanged.as_str(), "epoch_changed");

    // Agent süreci yeniden başladı (yeni dönem), yalnız 1 sn geçti, saat tutarlı.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(100);
    m.tick_from(&c);
    let json = m.to_json();
    c.new_epoch(1);
    let (m2, t) = restore(&c, &json);
    assert!(!m2.is_restricted());
    assert_eq!(released(&t), ReleaseReason::EpochChanged);
    assert!(t.persist, "eski kayıt temizlenmeli");
    assert_eq!(
        t.events,
        vec![RestrictionEvent::Released {
            reason: ReleaseReason::EpochChanged,
            consumed_ms: 100_000,
        }]
    );
    // Aynı kayıt yeniden yüklense de (başka dönemlerle) kısıtlama başlamaz.
    for _ in 0..3 {
        c.new_epoch(1);
        let (again, t) = restore(&c, &json);
        assert!(!again.is_restricted());
        assert_eq!(released(&t), ReleaseReason::EpochChanged);
    }
    // Yeniden başlatma benzetimi (monoton saat sıfırlandı) da aynı sonucu verir.
    c.new_epoch(90);
    assert_eq!(released(&restore(&c, &json).1), ReleaseReason::EpochChanged);

    // Çalışırken dönem değişirse de serbest.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(10);
    m.tick_from(&c);
    c.new_epoch(1);
    assert_eq!(released(&m.tick_from(&c)), ReleaseReason::EpochChanged);

    // Aynı dönemde yeniden yükleme (yalnız test kimliğiyle mümkün) sürer.
    let c = SimClock::new();
    let mut m = applied(&c, None);
    c.run(10);
    m.tick_from(&c);
    let json = m.to_json();
    c.run(5);
    let (m2, t) = restore(&c, &json);
    assert!(m2.is_restricted());
    assert_eq!(t.outcome, TransitionOutcome::Continued);
}

#[test]
fn s20_lost_time_evidence_fails_open() {
    type Hide = fn(&SimClock);
    let hides: [Hide; 3] = [
        |c| c.wall_missing.set(true),
        |c| c.mono_missing.set(true),
        |c| c.epoch_missing.set(true),
    ];
    for hide in hides {
        // Çalışırken.
        let c = SimClock::new();
        let mut m = applied(&c, None);
        c.run(10);
        m.tick_from(&c);
        hide(&c);
        c.run(1);
        assert_eq!(released(&m.tick_from(&c)), ReleaseReason::TimeEvidenceLost);
        assert!(!m.is_restricted());

        // Yeniden yüklemede.
        let c = SimClock::new();
        let mut m = applied(&c, None);
        c.run(10);
        m.tick_from(&c);
        let json = m.to_json();
        hide(&c);
        let (m2, t) = restore(&c, &json);
        assert_eq!(released(&t), ReleaseReason::TimeEvidenceLost);
        assert!(!m2.is_restricted());

        // Zaman kanıtı olmadan kısıtlama başlatılamaz.
        let c = SimClock::new();
        hide(&c);
        let mut m = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
        assert_eq!(
            m.apply_from(&req(1, None), &c).outcome,
            TransitionOutcome::ApplyRejected(RejectReason::TimeEvidenceMissing)
        );
        assert!(!m.is_restricted());
    }
}

#[test]
fn snapshot_and_event_names_are_stable() {
    let c = SimClock::new();
    let mut m = applied(&c, Some(90));
    c.run(30);
    m.tick_from(&c);
    assert_eq!(
        m.snapshot(&c.sample()).state,
        SnapshotState::Restricted {
            reason: RestrictionReason::DevFile,
            request_id: 1,
            requested_secs: 90,
            consumed_ms: 30_000,
            remaining_ms: 60_000,
            applied_wall_ms: T0_WALL,
            hard_deadline_wall_ms: T0_WALL + 90_000,
        }
    );
    // Zaman kanıtı olmayan görünüm son gözleme göre hesaplanır; panik yok.
    assert!(matches!(
        m.snapshot(&TimeSample::default()).state,
        SnapshotState::Restricted {
            remaining_ms: 60_000,
            ..
        }
    ));
    let json = m.to_json();
    assert_eq!(
        json,
        format!(
            "{{\"version\":1,\"restriction\":{{\"reason\":\"DEV_FILE\",\"request_id\":1,\
             \"requested_secs\":90,\"consumed_ms\":30000,\"applied_wall_ms\":{T0_WALL},\
             \"hard_deadline_wall_ms\":{},\"last_wall_ms\":{},\"last_mono_ms\":{},\"epoch\":1}}}}",
            T0_WALL + 90_000,
            T0_WALL + 30_000,
            T0_MONO + 30_000
        )
    );
    assert_eq!(ReleaseReason::Expired.as_str(), "expired");
    assert_eq!(ReleaseReason::AdminRelease.as_str(), "dev_release");
    assert_eq!(ReleaseReason::InternalError.as_str(), "fail_open");
    assert_eq!(RestrictionReason::DailyLimit.as_str(), "daily_limit");
    assert_eq!(
        RejectReason::AlreadyRestricted.as_str(),
        "already_restricted"
    );
    let t = m.release(ExternalRelease::Admin);
    assert_eq!(t.events[0].kind(), "RESTRICTION_RELEASED");
}
