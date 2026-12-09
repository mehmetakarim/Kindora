//! P1.E.6B.0 — ekran süreci gözetmeni (ADR-0016 §19).
//!
//! İki katman:
//! 1. Karar mantığı ([`Policy`]) ve denetim kanalı satırları: saf, saat
//!    dışarıdan verilir; her platformda çalışır.
//! 2. Süreç işlemleri (yalnız Unix'te, sahte ekran süreci `sh` betiğiyle):
//!    başlatma, kalp atışı izleme, sonlandırma, yeniden başlatma sınırı.
//!
//! DOĞRULAMAZ: gerçek pencere, Job Object, üst süreç doğrulaması, oturum —
//! bunlar gerçek Windows'ta `ci/p1e6b0-surface-process.ps1` ile sınanır.

use ipc_protocol::{now_ms, ActiveRestriction, RestrictionState, RestrictionStatus};
use std::time::{Duration, Instant};
use windows_session::surface::supervisor::{
    encode_heartbeat, encode_hello, encode_ping, exit_code, parse_heartbeat, parse_supervisor_line,
    valid_nonce, Action, Heartbeat, KillReason, Policy, SupervisorLine, HEARTBEAT_TIMEOUT,
    MAX_SPAWNS_PER_WINDOW, PROOF_LOSS_KILL_AFTER, RESPAWN_MAX, RESPAWN_MIN, SPAWN_PROOF_MAX_AGE,
    SPAWN_WINDOW, START_GRACE, UI_STALL_KILL_AFTER,
};
use windows_session::surface::{judge, Verdict, INVISIBLE_DEADLINE, MAX_PROOF_AGE};

const NONCE: &str = "0123456789abcdef0123456789abcdef";
const OTHER: &str = "ffffffffffffffffffffffffffffffff";

fn restricted(epoch: &str, id: u64) -> Verdict {
    let now = now_ms();
    let status = RestrictionStatus {
        state: RestrictionState::Restricted,
        active: Some(ActiveRestriction {
            reason: "dev_file".into(),
            request_id: id,
            remaining_ms: 600_000,
            hard_deadline_ms: now + 600_000,
        }),
        agent_epoch: Some(epoch.into()),
        ..RestrictionStatus::inactive(RestrictionState::Free, None, now)
    };
    let v = judge(&status, now);
    assert!(matches!(v, Verdict::Restricted(_)), "{v:?}");
    v
}

fn free() -> Verdict {
    Verdict::NotRestricted {
        code: "free",
        epoch: Some("aaaaaaaa".into()),
    }
}

fn untrusted(reason: &str) -> Verdict {
    Verdict::Untrusted(reason.into())
}

fn hb(seq: u64, visible: bool, ui_age_ms: u64) -> Result<Heartbeat, &'static str> {
    Ok(Heartbeat {
        seq,
        visible,
        ui_age_ms,
        proof_age_ms: Some(100),
    })
}

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

// ---- denetim kanalı -------------------------------------------------------

#[test]
fn heartbeat_lines_round_trip_and_reject_anything_else() {
    let beat = Heartbeat {
        seq: 7,
        visible: true,
        ui_age_ms: 120,
        proof_age_ms: Some(950),
    };
    let line = encode_heartbeat(NONCE, &beat);
    assert_eq!(parse_heartbeat(NONCE, &line), Ok(beat));
    let none = Heartbeat {
        proof_age_ms: None,
        visible: false,
        ..beat
    };
    assert_eq!(
        parse_heartbeat(NONCE, &encode_heartbeat(NONCE, &none)),
        Ok(none)
    );

    // Başka bir el sıkışma değeriyle üretilmiş satır kabul edilmez.
    assert_eq!(parse_heartbeat(OTHER, &line), Err("wrong_nonce"));
    for (bad, code) in [
        ("", "not_a_heartbeat"),
        ("ping 1", "not_a_heartbeat"),
        (&format!("hb {NONCE}"), "bad_sequence"),
        (&format!("hb {NONCE} x 1 0 0"), "bad_sequence"),
        (&format!("hb {NONCE} 1 2 0 0"), "bad_visible"),
        (&format!("hb {NONCE} 1 1 -5 0"), "bad_ui_age"),
        (&format!("hb {NONCE} 1 1 0"), "bad_proof_age"),
        (&format!("hb {NONCE} 1 1 0 abc"), "bad_proof_age"),
        (&format!("hb {NONCE} 1 1 0 0 extra"), "trailing_fields"),
    ] {
        assert_eq!(parse_heartbeat(NONCE, bad), Err(code), "{bad:?}");
    }
}

/// Kanalda yalnız "gözetmen yaşıyor" bilgisi vardır. Pencereyi gösterecek,
/// açık tutacak veya durum bildirecek hiçbir satır türü yoktur.
#[test]
fn control_channel_has_no_command_that_shows_or_keeps_the_window() {
    assert!(valid_nonce(NONCE));
    assert!(!valid_nonce("abc"));
    assert!(!valid_nonce("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"));
    assert_eq!(
        parse_supervisor_line(None, &encode_hello(NONCE)),
        Ok(SupervisorLine::Hello(NONCE.into()))
    );
    assert_eq!(
        parse_supervisor_line(Some(NONCE), &encode_ping(NONCE, 3)),
        Ok(SupervisorLine::Ping(3))
    );
    // El sıkışmadan önce veya yanlış değerle gelen satırlar reddedilir.
    assert_eq!(
        parse_supervisor_line(None, &encode_ping(NONCE, 1)),
        Err("ping_before_hello")
    );
    assert_eq!(
        parse_supervisor_line(Some(NONCE), &encode_ping(OTHER, 1)),
        Err("wrong_nonce")
    );
    assert_eq!(
        parse_supervisor_line(Some(NONCE), &encode_hello(OTHER)),
        Err("repeated_hello")
    );
    assert_eq!(parse_supervisor_line(None, "hello kisa"), Err("bad_nonce"));
    for forged in [
        "show",
        "keep",
        "RESTRICTED",
        &format!("show {NONCE}"),
        &format!("restricted {NONCE} 600000"),
        &format!("state {NONCE} RESTRICTED"),
        "{\"state\":\"RESTRICTED\"}",
    ] {
        assert_eq!(
            parse_supervisor_line(Some(NONCE), forged),
            Err("unknown_line"),
            "{forged:?}"
        );
        assert_eq!(parse_supervisor_line(None, forged), Err("unknown_line"));
    }
}

// ---- karar mantığı --------------------------------------------------------

#[test]
fn a_process_is_started_only_for_a_fresh_restricted_proof() {
    let t0 = Instant::now();
    let mut p = Policy::new();
    assert_eq!(p.decide(t0), Action::None, "başlangıçta süreç yok");
    for v in [
        free(),
        untrusted("disconnected"),
        untrusted("unavailable:engine_not_ready"),
        untrusted("unsupported"),
        untrusted("stale_snapshot"),
        untrusted("invalid:inconsistent_active"),
        Verdict::NotRestricted {
            code: "disabled",
            epoch: None,
        },
    ] {
        p.observe(&v, t0);
        assert_eq!(p.decide(t0), Action::None, "{v:?}");
    }
    p.observe(&restricted("aaaaaaaa", 1), t0);
    assert_eq!(p.decide(t0), Action::Spawn);
    // Kanıt bayatladıysa (gözetmenin sorgusu takıldı) süreç başlatılmaz.
    assert_eq!(p.decide(t0 + SPAWN_PROOF_MAX_AGE + ms(1)), Action::None);
    // Güvenilmeyen tek gözlem kanıtı hemen siler.
    p.observe(&untrusted("disconnected"), t0 + ms(500));
    assert_eq!(p.decide(t0 + ms(500)), Action::None);
}

#[test]
fn a_running_process_is_killed_when_trusted_state_is_lost() {
    for lost in [
        free(),
        untrusted("disconnected"),
        untrusted("unavailable:stale_snapshot"),
        untrusted("unsupported"),
        untrusted("invalid:bad"),
    ] {
        let t0 = Instant::now();
        let mut p = Policy::new();
        p.observe(&restricted("aaaaaaaa", 1), t0);
        p.child_spawned(t0);
        // Sağlıklı süreç: kalp atışı düzenli.
        p.heartbeat(hb(1, true, 50), t0 + ms(500));
        assert_eq!(p.decide(t0 + ms(600)), Action::None);
        // Kanıt kayboldu; süreç kalp atışına devam ediyor ama kapanmıyor.
        p.observe(&lost, t0 + ms(1_000));
        let mut seq = 1;
        let mut killed_at = None;
        for step in 0..200u64 {
            let now = t0 + ms(1_000 + step * 100);
            seq += 1;
            p.heartbeat(hb(seq, true, 50), now);
            p.observe(&lost, now);
            if let Action::Kill(reason) = p.decide(now) {
                assert_eq!(reason, KillReason::ProofLost, "{lost:?}");
                killed_at = Some(now);
                break;
            }
        }
        // Süre son doğrulanmış RESTRICTED anından (t0) ölçülür.
        let after = killed_at.expect("süreç sonlandırılmalıydı") - t0;
        assert!(after > PROOF_LOSS_KILL_AFTER, "{after:?}");
        assert!(after <= PROOF_LOSS_KILL_AFTER + ms(200), "{after:?}");
        assert!(after < INVISIBLE_DEADLINE);
        // Sağlıklı ekran süreci bundan önce kendiliğinden kapanır.
        assert!(MAX_PROOF_AGE < PROOF_LOSS_KILL_AFTER);
    }
}

#[test]
fn a_frozen_process_is_killed_even_while_the_restriction_is_valid() {
    let t0 = Instant::now();
    let mut p = Policy::new();
    p.observe(&restricted("aaaaaaaa", 1), t0);
    p.child_spawned(t0);
    p.heartbeat(hb(1, true, 10), t0 + ms(500));
    // Süreç tamamen dondu: kalp atışı yok. Agent hâlâ RESTRICTED diyor.
    let mut killed = None;
    for step in 0..100u64 {
        let now = t0 + ms(500 + step * 100);
        p.observe(&restricted("aaaaaaaa", 1), now);
        if let Action::Kill(r) = p.decide(now) {
            killed = Some((r, now - (t0 + ms(500))));
            break;
        }
    }
    let (reason, after) = killed.expect("donmuş süreç sonlandırılmalıydı");
    assert_eq!(reason, KillReason::HeartbeatLost);
    assert!(after > HEARTBEAT_TIMEOUT && after <= HEARTBEAT_TIMEOUT + ms(200));

    // Hiç kalp atışı göndermeyen süreç.
    let mut p = Policy::new();
    p.observe(&restricted("aaaaaaaa", 1), t0);
    p.child_spawned(t0);
    p.observe(&restricted("aaaaaaaa", 1), t0 + START_GRACE);
    assert_eq!(p.decide(t0 + START_GRACE), Action::None);
    p.observe(&restricted("aaaaaaaa", 1), t0 + START_GRACE + ms(100));
    assert_eq!(
        p.decide(t0 + START_GRACE + ms(100)),
        Action::Kill(KillReason::NeverStarted)
    );
}

#[test]
fn a_stalled_ui_thread_gets_the_process_killed() {
    let t0 = Instant::now();
    let mut p = Policy::new();
    p.observe(&restricted("aaaaaaaa", 1), t0);
    p.child_spawned(t0);
    let limit = UI_STALL_KILL_AFTER.as_millis() as u64;
    // Pencere yokken UI yaşı önemsizdir (pencere kalamaz).
    p.heartbeat(hb(1, false, limit + 5_000), t0 + ms(100));
    assert_eq!(p.decide(t0 + ms(100)), Action::None);
    p.heartbeat(hb(2, true, limit), t0 + ms(200));
    assert_eq!(p.decide(t0 + ms(200)), Action::None);
    // Kalp atışı iş parçacığı çalışıyor ama UI iş parçacığı yanıt vermiyor.
    p.heartbeat(hb(3, true, limit + 1), t0 + ms(300));
    assert_eq!(p.decide(t0 + ms(300)), Action::Kill(KillReason::UiStalled));
}

/// OBS-016 — yanlış pozitif olmamalı: UI yaşı eşiğin altında kaldıkça süreç,
/// kalp atışları gecikse de (zaman aşımının altında) sonlandırılmaz; sayaçlar
/// en uzun kalp atışı aralığını ve en yüksek UI yaşını tutar.
#[test]
fn a_healthy_ui_is_never_killed_and_the_worst_values_are_recorded() {
    let t0 = Instant::now();
    let mut p = Policy::new();
    p.observe(&restricted("aaaaaaaa", 1), t0);
    p.child_spawned(t0);
    let limit = UI_STALL_KILL_AFTER.as_millis() as u64;
    let mut at = t0;
    for seq in 1..=600u64 {
        // Çoğu aralık 500 ms; arada bir 2,5 sn (zaman aşımı 3 sn'nin altında).
        at += ms(if seq % 100 == 0 { 2_500 } else { 500 });
        p.observe(&restricted("aaaaaaaa", 1), at);
        let ui_age = if seq % 50 == 0 { limit - 1 } else { 180 };
        p.heartbeat(hb(seq, true, ui_age), at);
        assert_eq!(p.decide(at), Action::None, "seq {seq}");
    }
    assert_eq!(p.stats.heartbeats, 600);
    assert_eq!(p.stats.hb_gap_max_ms, 2_500);
    assert_eq!(p.stats.hb_gaps_over_1s, 6);
    assert_eq!(p.stats.ui_age_max_ms, limit - 1);
}

#[test]
fn a_forged_or_replayed_heartbeat_gets_the_process_killed() {
    let t0 = Instant::now();
    for bad in [
        parse_heartbeat(NONCE, &encode_heartbeat(OTHER, &hb(2, true, 0).unwrap())),
        parse_heartbeat(NONCE, "hb"),
        // Sıra geri gitti (yeniden oynatma).
        hb(1, true, 0),
    ] {
        let mut p = Policy::new();
        p.observe(&restricted("aaaaaaaa", 1), t0);
        p.child_spawned(t0);
        p.heartbeat(hb(1, true, 0), t0 + ms(100));
        assert_eq!(p.decide(t0 + ms(100)), Action::None);
        p.heartbeat(bad, t0 + ms(200));
        assert_eq!(
            p.decide(t0 + ms(200)),
            Action::Kill(KillReason::BadHeartbeat),
            "{bad:?}"
        );
        assert!(p.bad_heartbeat().is_some());
        assert_eq!(p.stats.rejected_heartbeats, 1);
    }
}

#[test]
fn an_agent_restart_ends_the_process_of_the_previous_epoch() {
    let t0 = Instant::now();
    let mut p = Policy::new();
    p.observe(&restricted("aaaaaaaa", 1), t0);
    p.child_spawned(t0);
    p.heartbeat(hb(1, true, 0), t0 + ms(100));
    // Aynı dönemde yeni istek: süreç kendi sorgusuyla günceller; sonlandırılmaz.
    p.observe(&restricted("aaaaaaaa", 2), t0 + ms(200));
    assert_eq!(p.decide(t0 + ms(200)), Action::None);
    // Yeni dönem: eski sürecin kanıtı kullanılmaz.
    p.observe(&restricted("bbbbbbbb", 1), t0 + ms(300));
    assert_eq!(
        p.decide(t0 + ms(300)),
        Action::Kill(KillReason::EpochChanged)
    );
    p.child_exited(None, t0 + ms(300));
    // Yeni dönemin kısıtlaması, bekleme süresinden sonra yeni süreçle gösterilir.
    assert_eq!(p.decide(t0 + ms(400)), Action::None);
    let later = t0 + ms(300) + RESPAWN_MAX;
    p.observe(&restricted("bbbbbbbb", 1), later);
    assert_eq!(p.decide(later), Action::Spawn);
}

#[test]
fn a_window_closed_by_the_user_is_not_reopened_for_the_same_restriction() {
    let t0 = Instant::now();
    let mut p = Policy::new();
    p.observe(&restricted("aaaaaaaa", 5), t0);
    p.child_spawned(t0);
    p.child_exited(Some(exit_code::DISMISSED), t0 + ms(3_000));
    for step in 0..100u64 {
        let now = t0 + ms(3_000 + step * 1_000);
        p.observe(&restricted("aaaaaaaa", 5), now);
        assert_eq!(p.decide(now), Action::None, "aynı kısıtlama yeniden açıldı");
    }
    // Yeni kısıtlama (başka istek) yeniden gösterilir.
    let now = t0 + ms(200_000);
    p.observe(&restricted("aaaaaaaa", 6), now);
    assert_eq!(p.decide(now), Action::Spawn);
    // Kısıtlama bitince kapatma kaydı silinir.
    let mut p = Policy::new();
    p.observe(&restricted("aaaaaaaa", 5), t0);
    p.child_spawned(t0);
    p.child_exited(Some(exit_code::DISMISSED), t0 + ms(1_000));
    p.observe(&free(), t0 + ms(2_000));
    p.observe(&restricted("aaaaaaaa", 5), t0 + ms(60_000));
    assert_eq!(p.decide(t0 + ms(60_000)), Action::Spawn);
}

/// Sürekli hemen ölen süreç, yoğun bir yeniden başlatma döngüsüne yol açmaz.
#[test]
fn restarts_are_rate_limited() {
    let t0 = Instant::now();
    let mut p = Policy::new();
    let mut spawn_times = Vec::new();
    // 10 dakika boyunca 100 ms adımlarla: süreç başlar başlamaz çöker.
    for step in 0..6_000u64 {
        let now = t0 + ms(step * 100);
        p.observe(&restricted("aaaaaaaa", 1), now);
        if p.decide(now) == Action::Spawn {
            p.child_spawned(now);
            spawn_times.push(now);
            p.child_exited(Some(1), now + ms(50));
        }
    }
    // İki başlatma arası en az RESPAWN_MIN; herhangi bir 60 sn'de en çok sınır kadar.
    for w in spawn_times.windows(2) {
        assert!(w[1] - w[0] >= RESPAWN_MIN, "{:?}", w[1] - w[0]);
    }
    for (i, start) in spawn_times.iter().enumerate() {
        let in_window = spawn_times[i..]
            .iter()
            .filter(|t| **t - *start < SPAWN_WINDOW)
            .count();
        assert!(
            in_window <= MAX_SPAWNS_PER_WINDOW,
            "{in_window} başlatma / 60 sn"
        );
    }
    assert!(spawn_times.len() >= 10, "{} başlatma", spawn_times.len());
    assert!(
        spawn_times.len() <= 10 * 60 / (RESPAWN_MAX.as_secs() as usize) + MAX_SPAWNS_PER_WINDOW,
        "{} başlatma",
        spawn_times.len()
    );
    assert_eq!(p.stats.spawns, spawn_times.len() as u64);

    // Düzenli kapanan süreç (kısıtlama bitti) yeni kısıtlamada kısa beklemeyle açılır.
    let mut p = Policy::new();
    p.observe(&restricted("aaaaaaaa", 1), t0);
    p.child_spawned(t0);
    p.child_exited(Some(exit_code::HIDDEN), t0 + ms(1_000));
    p.observe(&restricted("aaaaaaaa", 2), t0 + ms(1_500));
    assert_eq!(p.decide(t0 + ms(1_500)), Action::None);
    p.observe(&restricted("aaaaaaaa", 2), t0 + ms(1_000) + RESPAWN_MIN);
    assert_eq!(p.decide(t0 + ms(1_000) + RESPAWN_MIN), Action::Spawn);
}

// ---- süreç işlemleri (sahte ekran süreci) ---------------------------------

#[cfg(unix)]
mod processes {
    use super::*;
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};
    use windows_session::surface::supervisor::{start, Launched, Launcher, SupervisorStats};
    use windows_session::surface::{Observation, StatusSource};

    #[derive(Clone, Copy, PartialEq)]
    enum Agent {
        Free,
        Restricted(u64),
        Down,
    }

    struct Scripted(Arc<Mutex<Agent>>);

    impl StatusSource for Scripted {
        fn poll(&mut self) -> Observation {
            let now = now_ms();
            let status = match *self.0.lock().unwrap() {
                Agent::Down => return Observation::Disconnected("scripted".into()),
                Agent::Free => RestrictionStatus {
                    agent_epoch: Some("aaaaaaaa".into()),
                    ..RestrictionStatus::inactive(RestrictionState::Free, None, now)
                },
                Agent::Restricted(id) => RestrictionStatus {
                    state: RestrictionState::Restricted,
                    active: Some(ActiveRestriction {
                        reason: "dev_file".into(),
                        request_id: id,
                        remaining_ms: 600_000,
                        hard_deadline_ms: now + 600_000,
                    }),
                    agent_epoch: Some("aaaaaaaa".into()),
                    ..RestrictionStatus::inactive(RestrictionState::Free, None, now)
                },
            };
            Observation::Status {
                status,
                rtt: Duration::from_millis(1),
            }
        }
    }

    /// Sahte ekran süreci: el sıkışmayı okur, sonra betiğin gövdesini çalıştırır.
    /// Gövdede `$nonce` kullanılabilir. Başlatılan süreçlerin PID'leri kaydedilir.
    struct Fake {
        body: &'static str,
        pids: Arc<Mutex<Vec<u32>>>,
    }

    impl Launcher for Fake {
        fn launch(&mut self) -> std::io::Result<Launched> {
            let script = format!("read -r hello; nonce=${{hello#hello }}; {}", self.body);
            let child = Command::new("sh")
                .args(["-c", &script])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            self.pids.lock().unwrap().push(child.id());
            Ok(Launched {
                child,
                lifetime: None,
            })
        }
    }

    /// Düzenli kalp atışı gönderen sağlıklı süreç.
    const HEALTHY: &str =
        "i=0; while :; do i=$((i+1)); echo \"hb $nonce $i 1 0 100\"; sleep 0.2; done";

    struct Rig {
        agent: Arc<Mutex<Agent>>,
        pids: Arc<Mutex<Vec<u32>>>,
        handle: Option<windows_session::surface::supervisor::SupervisorHandle>,
    }

    impl Rig {
        fn new(body: &'static str, initial: Agent) -> Rig {
            let agent = Arc::new(Mutex::new(initial));
            let pids = Arc::new(Mutex::new(Vec::new()));
            let handle = start(
                Box::new(Scripted(agent.clone())),
                Box::new(Fake {
                    body,
                    pids: pids.clone(),
                }),
                Box::new(|| Ok(NONCE.to_string())),
            )
            .unwrap();
            Rig {
                agent,
                pids,
                handle: Some(handle),
            }
        }

        fn set(&self, a: Agent) {
            *self.agent.lock().unwrap() = a;
        }

        fn spawned(&self) -> usize {
            self.pids.lock().unwrap().len()
        }

        fn last_pid(&self) -> u32 {
            *self
                .pids
                .lock()
                .unwrap()
                .last()
                .expect("süreç başlatılmadı")
        }

        fn stop(mut self) -> SupervisorStats {
            self.handle.take().unwrap().stop()
        }
    }

    fn alive(pid: u32) -> bool {
        // SAFETY: sinyal 0 yalnız sürecin varlığını sorar. Zombi süreçler
        // gözetmen tarafından toplandığı için burada "yaşıyor" görünmez.
        unsafe { libc::kill(pid as i32, 0) == 0 }
    }

    fn wait(what: &str, limit: Duration, done: impl Fn() -> bool) -> Duration {
        let t = Instant::now();
        while !done() {
            assert!(t.elapsed() < limit, "{what} ({limit:?} içinde olmadı)");
            std::thread::sleep(Duration::from_millis(20));
        }
        t.elapsed()
    }

    #[test]
    fn process_exists_only_while_restricted_and_is_killed_on_proof_loss() {
        let rig = Rig::new(HEALTHY, Agent::Free);
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!(rig.spawned(), 0, "FREE iken süreç başlatıldı");

        rig.set(Agent::Restricted(1));
        wait("süreç başlamadı", Duration::from_secs(4), || {
            rig.spawned() == 1
        });
        let pid = rig.last_pid();
        std::thread::sleep(Duration::from_secs(3));
        assert!(alive(pid), "geçerli kısıtlamada süreç yaşamalı");
        assert_eq!(rig.spawned(), 1, "değişmeyen durumda yeni süreç başlatıldı");

        // Agent kayboldu. Sahte süreç kendiliğinden kapanmaz: gözetmen sonlandırır.
        rig.set(Agent::Down);
        let took = wait("süreç sonlandırılmadı", INVISIBLE_DEADLINE, || {
            !alive(pid)
        });
        eprintln!("MEASURE: kanıt kaybı -> süreç sonlandırıldı: {took:?}");
        assert!(took >= Duration::from_secs(4), "{took:?}");
        std::thread::sleep(Duration::from_secs(3));
        assert_eq!(rig.spawned(), 1, "kanıt yokken yeni süreç başlatıldı");
        let stats = rig.stop();
        assert_eq!((stats.spawns, stats.kills), (1, 1));
        assert!(stats.heartbeats > 10);
    }

    #[test]
    fn a_frozen_process_is_killed_and_replaced_with_backoff() {
        // Üç kalp atışından sonra süreç "donar" (yaşar ama susar).
        let rig = Rig::new(
            "i=0; while [ $i -lt 3 ]; do i=$((i+1)); echo \"hb $nonce $i 1 0 100\"; sleep 0.2; done; sleep 600",
            Agent::Restricted(1),
        );
        wait("süreç başlamadı", Duration::from_secs(4), || {
            rig.spawned() == 1
        });
        let first = rig.last_pid();
        let frozen_at = Instant::now() + Duration::from_millis(600);
        wait(
            "donmuş süreç sonlandırılmadı",
            Duration::from_secs(8),
            || !alive(first),
        );
        let took = Instant::now().saturating_duration_since(frozen_at);
        eprintln!("MEASURE: süreç dondu -> sonlandırıldı: ~{took:?}");
        assert!(took < Duration::from_secs(6), "{took:?}");
        // Kısıtlama sürüyor: bekleme süresinden sonra yeni süreç.
        wait("yeni süreç başlamadı", Duration::from_secs(10), || {
            rig.spawned() == 2
        });
        assert_ne!(rig.last_pid(), first);
        let stats = rig.stop();
        assert!(stats.kills >= 1);
        assert!(!alive(first));
    }

    #[test]
    fn a_process_with_a_forged_heartbeat_is_killed() {
        let rig = Rig::new(
            "echo \"hb ffffffffffffffffffffffffffffffff 1 1 0 100\"; sleep 600",
            Agent::Restricted(1),
        );
        wait("süreç başlamadı", Duration::from_secs(4), || {
            rig.spawned() == 1
        });
        let pid = rig.last_pid();
        let took = wait(
            "sahte kalp atışlı süreç sonlandırılmadı",
            Duration::from_secs(3),
            || !alive(pid),
        );
        eprintln!("MEASURE: sahte kalp atışı -> sonlandırıldı: {took:?}");
        let stats = rig.stop();
        assert!(stats.rejected_heartbeats >= 1);
        assert!(stats.kills >= 1);
    }

    #[test]
    fn a_crashing_process_does_not_cause_a_restart_storm() {
        let rig = Rig::new("exit 3", Agent::Restricted(1));
        std::thread::sleep(Duration::from_secs(9));
        // Beklemeler: 4 sn, 8 sn, ... → 9 sn'de en çok 3 başlatma.
        let n = rig.spawned();
        assert!((2..=3).contains(&n), "{n} başlatma / 9 sn");
        let stats = rig.stop();
        assert_eq!(stats.kills, 0);
    }

    #[test]
    fn a_dismissed_window_is_not_reopened_and_stop_leaves_no_process() {
        // İlk süreç: kullanıcı pencereyi kapattı (çıkış kodu 20).
        let rig = Rig::new(
            "if [ ! -e \"$KD_FAKE_MARK\" ]; then : > \"$KD_FAKE_MARK\"; echo \"hb $nonce 1 1 0 100\"; exit 20; fi; i=0; while :; do i=$((i+1)); echo \"hb $nonce $i 1 0 100\"; sleep 0.2; done",
            Agent::Free,
        );
        let mark = std::env::temp_dir().join(format!("kd-fake-{}", std::process::id()));
        let _ = std::fs::remove_file(&mark);
        // Ortam değişkeni alt sürece devralınır (yalnız bu test kullanır).
        std::env::set_var("KD_FAKE_MARK", &mark);
        rig.set(Agent::Restricted(1));
        wait("süreç başlamadı", Duration::from_secs(4), || {
            rig.spawned() == 1
        });
        std::thread::sleep(Duration::from_secs(6));
        assert_eq!(
            rig.spawned(),
            1,
            "kapatılan pencere aynı kısıtlama için yeniden açıldı"
        );
        // Yeni kısıtlama: yeniden gösterilir.
        rig.set(Agent::Restricted(2));
        wait(
            "yeni kısıtlama için süreç başlamadı",
            Duration::from_secs(6),
            || rig.spawned() == 2,
        );
        let pid = rig.last_pid();
        assert!(alive(pid));
        // Gözetmen dururken süreç bırakılmaz (sahte süreç kanalı izlemez → sonlandırılır).
        let stats = rig.stop();
        assert!(!alive(pid), "gözetmen durduktan sonra süreç kaldı");
        assert_eq!(stats.spawns, 2);
        let _ = std::fs::remove_file(&mark);
    }
}
