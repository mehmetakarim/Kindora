//! P1.E.6A — `RestrictionSurface` karar mantığı (ADR-0016 §18).
//!
//! Saf model: pencere API'si yok, saat testte verilir. Gerçek Win32 penceresi
//! `surface_window.rs` (yalnız Windows) ve `ci/p1e6a-restriction-surface.ps1`
//! ile sınanır. Buradaki "pencere" [`apply`] ile benzetilir: UI iş
//! parçacığının yaptığı gibi kararı uygular.

use ipc_protocol::{ActiveRestriction, RestrictionState, RestrictionStatus};
use std::time::{Duration, Instant};
use windows_session::surface::{
    judge, render, watchdog_action, Controller, Desired, Observation, SurfaceState, Verdict, View,
    WatchdogAction, INVISIBLE_DEADLINE, MAX_PROOF_AGE, MAX_SNAPSHOT_SKEW_MS, POLL_INTERVAL,
    UI_TICK, WATCHDOG_FORCE_HIDE_AFTER, WATCHDOG_TERMINATE_AFTER, WATCHDOG_TICK,
};

const WALL: u64 = 1_793_600_000_000;

fn status(state: RestrictionState, detail: Option<&str>, epoch: Option<&str>) -> RestrictionStatus {
    RestrictionStatus {
        agent_epoch: epoch.map(str::to_owned),
        ..RestrictionStatus::inactive(state, detail, WALL)
    }
}

fn restricted(epoch: &str, request_id: u64, remaining_ms: u64) -> RestrictionStatus {
    RestrictionStatus {
        state: RestrictionState::Restricted,
        active: Some(ActiveRestriction {
            reason: "dev_file".into(),
            request_id,
            remaining_ms,
            hard_deadline_ms: WALL + remaining_ms,
        }),
        ..status(RestrictionState::Free, None, Some(epoch))
    }
}

fn obs(status: RestrictionStatus) -> Observation {
    Observation::Status {
        status,
        rtt: Duration::from_millis(1),
    }
}

/// Benzetimli ekran: denetleyici + "pencere açık mı".
struct Sim {
    c: Controller,
    base: Instant,
}

impl Sim {
    fn new() -> Sim {
        Sim {
            c: Controller::new(),
            base: Instant::now(),
        }
    }

    fn at(&self, ms: u64) -> Instant {
        self.base + Duration::from_millis(ms)
    }

    /// `ms` anında bir gözlem ve hemen ardından UI adımı.
    fn step(&mut self, ms: u64, o: &Observation) -> Verdict {
        let v = self.c.observe(o, self.at(ms), WALL);
        self.apply(ms);
        v
    }

    /// UI iş parçacığının yaptığı: kararı pencereye uygular.
    fn apply(&mut self, ms: u64) -> Desired {
        let d = self.c.desired(self.at(ms));
        match &d {
            Desired::Show(_) => self.c.window_shown(),
            Desired::Hide(_) => self.c.window_hidden(),
        }
        d
    }

    fn visible(&self) -> bool {
        self.c.window_visible()
    }

    fn state(&self, ms: u64) -> SurfaceState {
        self.c.state(self.at(ms))
    }

    fn hide_reason(&self, ms: u64) -> String {
        match self.c.desired(self.at(ms)) {
            Desired::Hide(r) => r,
            Desired::Show(v) => panic!("gizli bekleniyordu: {v:?}"),
        }
    }
}

#[test]
fn starts_without_a_window_and_without_trusted_state() {
    let s = Sim::new();
    assert!(!s.visible());
    assert_eq!(s.state(0), SurfaceState::Unavailable);
    assert_eq!(s.hide_reason(0), "no_observation");
    assert_eq!(s.c.stats.windows_created, 0);
}

#[test]
fn restricted_shows_free_and_disabled_hide() {
    let mut s = Sim::new();
    // FREE: pencere yok, durum güvenilir.
    s.step(
        0,
        &obs(status(RestrictionState::Free, None, Some("aaaaaaaa"))),
    );
    assert!(!s.visible());
    assert_eq!(s.state(0), SurfaceState::Hidden);

    // RESTRICTED: pencere açılır.
    let v = s.step(1000, &obs(restricted("aaaaaaaa", 42, 600_000)));
    assert!(matches!(v, Verdict::Restricted(_)));
    assert!(s.visible());
    assert_eq!(s.state(1000), SurfaceState::Visible);

    // Aynı durum yinelenir: yeni pencere oluşturulmaz.
    for i in 2..60 {
        s.step(
            i * 1000,
            &obs(restricted("aaaaaaaa", 42, 600_000 - i * 1000)),
        );
        assert!(s.visible());
    }
    assert_eq!(s.c.stats.windows_created, 1);
    assert_eq!(s.c.stats.windows_closed, 0);

    // Kalan süre agent'ın son yanıtıdır; helper ileri saymaz.
    match s.c.desired(s.at(59_900)) {
        Desired::Show(view) => assert_eq!(view.remaining_ms, 600_000 - 59_000),
        other => panic!("{other:?}"),
    }

    // FREE (süre doldu / DEV release / dosya kaldırıldı): önce Closing, sonra Hidden.
    s.c.observe(
        &obs(status(RestrictionState::Free, None, Some("aaaaaaaa"))),
        s.at(60_000),
        WALL,
    );
    assert_eq!(s.state(60_000), SurfaceState::Closing);
    assert_eq!(s.hide_reason(60_000), "free");
    s.apply(60_000);
    assert!(!s.visible());
    assert_eq!(s.state(60_000), SurfaceState::Hidden);
    assert_eq!(s.c.stats.windows_closed, 1);

    // DISABLED: pencere yok.
    s.step(
        61_000,
        &obs(status(
            RestrictionState::Disabled,
            Some("not_enabled"),
            None,
        )),
    );
    assert!(!s.visible());
    assert_eq!(s.state(61_000), SurfaceState::Hidden);
    assert_eq!(s.hide_reason(61_000), "disabled");
    assert_eq!(s.c.stats.windows_created, 1);
}

#[test]
fn every_untrusted_observation_fails_open_at_once() {
    let mut stale = restricted("aaaaaaaa", 42, 600_000);
    stale.computed_at_ms = WALL - MAX_SNAPSHOT_SKEW_MS - 1;
    let mut future = restricted("aaaaaaaa", 42, 600_000);
    future.computed_at_ms = WALL + MAX_SNAPSHOT_SKEW_MS + 1;
    let mut no_epoch = restricted("aaaaaaaa", 42, 600_000);
    no_epoch.agent_epoch = None;
    let mut no_active = restricted("aaaaaaaa", 42, 600_000);
    no_active.active = None;
    let mut zero = restricted("aaaaaaaa", 42, 600_000);
    zero.active.as_mut().unwrap().remaining_ms = 0;
    let mut too_long = restricted("aaaaaaaa", 42, 600_000);
    too_long.active.as_mut().unwrap().remaining_ms = 1_800_001;
    let mut version = restricted("aaaaaaaa", 42, 600_000);
    version.snapshot_version = 2;

    let cases: Vec<(&str, Observation)> = vec![
        (
            "unavailable:engine_not_ready",
            obs(status(
                RestrictionState::Unavailable,
                Some("engine_not_ready"),
                None,
            )),
        ),
        (
            "unavailable:stale_snapshot",
            obs(status(
                RestrictionState::Unavailable,
                Some("stale_snapshot"),
                None,
            )),
        ),
        (
            "unavailable:invalid_response",
            obs(status(
                RestrictionState::Unavailable,
                Some("invalid_response"),
                None,
            )),
        ),
        (
            "unavailable:retry_pending",
            obs(status(
                RestrictionState::Unavailable,
                Some("retry_pending"),
                None,
            )),
        ),
        (
            "unsupported",
            obs(status(RestrictionState::Unsupported, None, None)),
        ),
        (
            "disconnected",
            Observation::Disconnected("connection closed by agent".into()),
        ),
        ("stale_snapshot", obs(stale)),
        ("stale_snapshot", obs(future)),
        ("missing_epoch", obs(no_epoch)),
        ("invalid:inconsistent_active", obs(no_active)),
        ("invalid:remaining_out_of_range", obs(zero)),
        ("invalid:remaining_out_of_range", obs(too_long)),
        ("invalid:unsupported_snapshot_version", obs(version)),
    ];
    for (want, bad) in cases {
        // 1) Pencere açıkken: önceki RESTRICTED bilgisiyle tutulmaz.
        let mut s = Sim::new();
        s.step(0, &obs(restricted("aaaaaaaa", 42, 600_000)));
        assert!(s.visible(), "{want}");
        let v = s.c.observe(&bad, s.at(1000), WALL);
        assert_eq!(v, Verdict::Untrusted(want.into()), "{want}");
        assert_eq!(s.state(1000), SurfaceState::Closing, "{want}");
        assert_eq!(s.hide_reason(1000), want);
        s.apply(1000);
        assert!(!s.visible(), "{want}");
        assert_eq!(s.state(1000), SurfaceState::Unavailable, "{want}");

        // 2) Pencere kapalıyken: hiç açılmaz.
        let mut s = Sim::new();
        for i in 0..10 {
            s.step(i * 1000, &bad);
            assert!(!s.visible(), "{want}");
        }
        assert_eq!(s.c.stats.windows_created, 0, "{want}");
        assert_eq!(s.state(9000), SurfaceState::Unavailable, "{want}");
    }
}

#[test]
fn a_silent_query_loop_cannot_keep_the_window_open() {
    // Sorgu iş parçacığı takıldı: yeni gözlem yok. UI kanıtın yaşına bakar.
    let mut s = Sim::new();
    s.step(0, &obs(restricted("aaaaaaaa", 42, 600_000)));
    let limit = MAX_PROOF_AGE.as_millis() as u64;
    assert!(matches!(s.apply(limit), Desired::Show(_)));
    assert!(s.visible());
    assert_eq!(s.state(limit + 1), SurfaceState::Closing);
    assert_eq!(s.apply(limit + 1), Desired::Hide("proof_expired".into()));
    assert!(!s.visible());
    assert_eq!(s.state(limit + 1), SurfaceState::Unavailable);
    // Sorgu geri gelince yeniden gösterilir.
    s.step(20_000, &obs(restricted("aaaaaaaa", 42, 580_000)));
    assert!(s.visible());
    assert_eq!(s.c.stats.windows_created, 2);
}

#[test]
fn agent_restart_invalidates_the_open_window() {
    let mut s = Sim::new();
    s.step(0, &obs(restricted("aaaaaaaa", 42, 600_000)));
    assert!(s.visible());
    // Yeni dönem, yine RESTRICTED: açık pencere önceki döneme aittir → kapanır.
    let v =
        s.c.observe(&obs(restricted("bbbbbbbb", 43, 600_000)), s.at(1000), WALL);
    assert_eq!(v, Verdict::Untrusted("epoch_changed".into()));
    s.apply(1000);
    assert!(!s.visible());
    // Yeni dönemin kısıtlaması ancak sonraki doğrulanmış anlık görüntüyle.
    s.step(2000, &obs(restricted("bbbbbbbb", 43, 599_000)));
    assert!(s.visible());
    assert_eq!(s.c.stats.windows_created, 2);

    // Olağan durum: yeniden başlayan agent FREE bildirir.
    let mut s = Sim::new();
    s.step(0, &obs(restricted("aaaaaaaa", 42, 600_000)));
    s.step(1000, &Observation::Disconnected("agent stopped".into()));
    assert!(!s.visible());
    s.step(
        5000,
        &obs(status(RestrictionState::Free, None, Some("bbbbbbbb"))),
    );
    assert!(!s.visible());
    assert_eq!(s.state(5000), SurfaceState::Hidden);
    assert_eq!(s.c.stats.windows_created, 1);
}

#[test]
fn closing_the_window_never_changes_or_reopens_the_same_restriction() {
    let mut s = Sim::new();
    s.step(0, &obs(restricted("aaaaaaaa", 42, 600_000)));
    assert!(s.visible());
    // Kullanıcı kapattı (WM_CLOSE): pencere gider.
    s.c.dismissed_by_user();
    s.c.window_hidden();
    // Agent hâlâ RESTRICTED diyor; aynı kısıtlama için yeniden açılmaz.
    for i in 1..20 {
        let v = s.step(
            i * 1000,
            &obs(restricted("aaaaaaaa", 42, 600_000 - i * 1000)),
        );
        assert!(
            matches!(v, Verdict::Restricted(_)),
            "agent'ın durumu değişmedi"
        );
        assert!(!s.visible());
        assert_eq!(s.hide_reason(i * 1000), "dismissed_by_user");
        assert_eq!(s.state(i * 1000), SurfaceState::Hidden);
    }
    assert_eq!(s.c.stats.windows_created, 1);
    assert_eq!(s.c.stats.dismissed_by_user, 1);
    // Kısıtlama bitti ve YENİ bir kısıtlama geldi: yeniden gösterilir.
    s.step(
        30_000,
        &obs(status(RestrictionState::Free, None, Some("aaaaaaaa"))),
    );
    s.step(31_000, &obs(restricted("aaaaaaaa", 43, 600_000)));
    assert!(s.visible());
    assert_eq!(s.c.stats.windows_created, 2);
}

#[test]
fn judge_accepts_only_a_fresh_consistent_restricted_snapshot() {
    match judge(&restricted("0a1b2c3d", 7, 15_000), WALL + 300) {
        Verdict::Restricted(p) => {
            assert_eq!(p.epoch, "0a1b2c3d");
            assert_eq!(p.request_id, 7);
            assert_eq!(p.remaining_ms, 15_000);
            assert_eq!(p.age_at_receipt_ms, 300);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        judge(
            &status(RestrictionState::Free, None, Some("0a1b2c3d")),
            WALL
        ),
        Verdict::NotRestricted {
            code: "free",
            epoch: Some("0a1b2c3d".into())
        }
    );
    assert_eq!(
        judge(
            &status(RestrictionState::Disabled, Some("not_enabled"), None),
            WALL
        ),
        Verdict::NotRestricted {
            code: "disabled",
            epoch: None
        }
    );
}

#[test]
fn watchdog_thresholds_fit_inside_the_ten_second_deadline() {
    use WatchdogAction::*;
    let s = Duration::from_secs;
    // Görünür pencere yoksa watchdog hiçbir şey yapmaz.
    assert_eq!(watchdog_action(false, s(3600)), None);
    assert_eq!(watchdog_action(true, s(0)), None);
    assert_eq!(watchdog_action(true, MAX_PROOF_AGE), None);
    assert_eq!(watchdog_action(true, WATCHDOG_FORCE_HIDE_AFTER), ForceHide);
    assert_eq!(
        watchdog_action(true, WATCHDOG_TERMINATE_AFTER - Duration::from_millis(1)),
        ForceHide
    );
    assert_eq!(watchdog_action(true, WATCHDOG_TERMINATE_AFTER), Terminate);
    assert_eq!(watchdog_action(true, s(3600)), Terminate);

    // Sıralama: UI kendi kapatır < watchdog ister < watchdog sonlandırır < sınır.
    assert!(MAX_PROOF_AGE + UI_TICK < WATCHDOG_FORCE_HIDE_AFTER);
    assert!(WATCHDOG_FORCE_HIDE_AFTER < WATCHDOG_TERMINATE_AFTER);
    // En kötü durum: son kanıt + sonlandırma eşiği + bir watchdog adımı +
    // kanıtın kaybını fark etmek için bir sorgu aralığı.
    assert!(WATCHDOG_TERMINATE_AFTER + WATCHDOG_TICK + POLL_INTERVAL < INVISIBLE_DEADLINE);
    assert_eq!(INVISIBLE_DEADLINE, s(10));
}

/// P1.E.6B.1 — tam boyutlu görünümün geçici metni: Türkçe, çocuk dostu, açık
/// DEV göstergesi, agent'ın kalan süresi, yardım ve kurtarma açıklaması;
/// cezalandırıcı / korkutucu ifade, yol, kimlik, teknik ayrıntı yok.
#[test]
fn full_size_text_is_turkish_child_friendly_and_not_punitive() {
    let text = windows_session::surface::render_full(&View {
        reason: "dev_file".into(),
        remaining_ms: 581_000,
        snapshot_age_ms: 1_340,
        request_id: 42,
    });
    assert_eq!(text.title, "Kindora");
    assert!(text.dev.contains("DEV / TEST MODU"));
    assert!(text.dev.contains("gerçek kısıtlama değildir"));
    assert!(text.headline.contains("mola"));
    assert_eq!(text.remaining, "Kalan süre: 09:41");
    assert!(text.help.contains("büyüğüne haber ver"));
    assert!(text.help.contains("X ile kapatılabilir"));
    assert!(text.help.contains("hiçbir şeyi engellemez"));
    assert_eq!(text.blocks().len(), 6);
    let all = text.blocks().join(" ").to_lowercase();
    for forbidden in [
        "c:\\",
        "s-1-",
        "request",
        "agent",
        "yasak",
        "ceza",
        "kilit",
        "engellendi",
        "uyarı",
        "hata",
        "tehlike",
        "son şans",
        "!",
    ] {
        assert!(!all.contains(forbidden), "{forbidden}: {all}");
    }
    // Kalan süre yukarı yuvarlanır.
    let one = windows_session::surface::render_full(&View {
        reason: "x".into(),
        remaining_ms: 1,
        snapshot_age_ms: 0,
        request_id: 1,
    });
    assert_eq!(one.remaining, "Kalan süre: 00:01");
}

#[test]
fn window_text_is_turkish_diagnostic_and_not_punitive() {
    let text = render(&View {
        reason: "dev_file".into(),
        remaining_ms: 581_000,
        snapshot_age_ms: 1_340,
        request_id: 42,
    });
    for needed in [
        "Kindora kısıtlama prototipi",
        "DEV / TEST MODU",
        "Mevcut durum: Kısıtlı",
        "Kalan süre: 09:41",
        "Bağlantı durumu: agent bağlı",
        "anlık görüntü yaşı 1.3 sn",
        "kapatabilirsiniz",
    ] {
        assert!(text.contains(needed), "{needed}: {text}");
    }
    // Kalan süre yukarı yuvarlanır: 1 ms kaldıysa 00:01, 0 gösterilmez.
    let view = |ms| View {
        reason: "x".into(),
        remaining_ms: ms,
        snapshot_age_ms: 0,
        request_id: 1,
    };
    assert!(render(&view(1)).contains("Kalan süre: 00:01"));
    assert!(render(&view(1_800_000)).contains("Kalan süre: 30:00"));
    // Yol, kimlik veya cezalandırıcı ifade yok.
    for forbidden in ["C:\\", "S-1-", "request", "yasak", "ceza", "kilit"] {
        assert!(!text.to_lowercase().contains(forbidden), "{forbidden}");
    }
}

/// Bağlantı kurulamadığında kaynak yoğun yeniden deneme yapmaz: beklerken
/// bağlanmayı denemez ve her durumda "bağlantı yok" bildirir (fail-open).
#[cfg(unix)]
#[test]
fn agent_source_reports_disconnected_and_does_not_retry_in_a_tight_loop() {
    use windows_session::surface::{AgentSource, StatusSource};
    use windows_session::HelperConfig;
    let cfg = HelperConfig {
        socket_path: std::env::temp_dir()
            .join(format!("kindora-e6a-none-{}.sock", std::process::id())),
        ..Default::default()
    };
    let mut source = AgentSource::new(cfg);
    match source.poll() {
        Observation::Disconnected(e) => assert!(e.contains("connect failed"), "{e}"),
        other => panic!("{other:?}"),
    }
    // Bekleme süresi (1 sn) dolmadan yapılan 1000 sorgu bağlanmayı denemez.
    let started = Instant::now();
    for _ in 0..1000 {
        assert_eq!(
            source.poll(),
            Observation::Disconnected("retry_pending".into())
        );
    }
    assert!(started.elapsed() < Duration::from_millis(900));
    // Her gözlem ekran için "güvenilir durum yok" demektir.
    let mut c = Controller::new();
    c.observe(&source.poll(), Instant::now(), WALL);
    assert_eq!(c.state(Instant::now()), SurfaceState::Unavailable);
}

/// Kimlik doğrulaması istenen kaynak (ekran rolleri), kimliği doğrulanamayan
/// sunucuya hiçbir şey göndermez ve yanıtını kullanmaz: sonuç her zaman
/// "bağlantı yok"tur (fail-open). Unix geliştirme taşımasında doğrulama
/// yapılamadığı için her sunucu reddedilir.
#[cfg(unix)]
#[test]
fn a_source_that_requires_a_verified_agent_never_talks_to_an_unverified_server() {
    use ipc_protocol::transport::unix_dev::DevListener;
    use std::io::Read;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;
    use windows_session::surface::{AgentSource, StatusSource};
    use windows_session::HelperConfig;

    // Dinleyici klasörünü sahibine özel yapar: kendi alt klasörü gerekir.
    let dir = std::env::temp_dir().join(format!("kindora-e6b0a-fake-{}", std::process::id()));
    let path = dir.join("agent.sock");
    let listener = DevListener::bind(&path).unwrap();
    let (accepted, received) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let stop = Arc::new(AtomicBool::new(false));
    let server = {
        let (accepted, received, stop) = (accepted.clone(), received.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                if let Ok(Some((mut stream, _))) = listener.accept(Duration::from_millis(50)) {
                    accepted.fetch_add(1, Ordering::SeqCst);
                    let mut buf = [0u8; 256];
                    while let Ok(n) = stream.read(&mut buf) {
                        if n == 0 {
                            break;
                        }
                        received.fetch_add(n, Ordering::SeqCst);
                    }
                }
            }
        })
    };

    let cfg = HelperConfig {
        socket_path: path.clone(),
        verify_agent_server: true,
        ..Default::default()
    };
    let mut source = AgentSource::new(cfg);
    assert_eq!(
        source.poll(),
        Observation::Disconnected("agent_unverified:unsupported_platform".into())
    );
    // Bekleme dolmadan yeniden bağlanmaz.
    for _ in 0..100 {
        assert_eq!(
            source.poll(),
            Observation::Disconnected("retry_pending".into())
        );
    }
    let mut c = Controller::new();
    c.observe(&source.poll(), Instant::now(), WALL);
    assert_eq!(c.state(Instant::now()), SurfaceState::Unavailable);

    // Sunucu tek bayt almadı: sorgu gönderilmedi. (İstemci bağlantıyı hemen
    // bıraktığı için sunucunun onu kabul etmiş olması beklenmez.)
    std::thread::sleep(Duration::from_millis(200));
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
    assert!(accepted.load(Ordering::SeqCst) <= 1);
    assert_eq!(received.load(Ordering::SeqCst), 0);
    let _ = std::fs::remove_dir_all(dir);
}
