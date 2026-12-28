//! P1.E.5B — `GET_RESTRICTION` yanıtlarının helper tarafında sınıflandırılması
//! (ADR-0016 §17).
//!
//! Sahte bir agent (bellek içi akış, gerçek çerçeveleme) betiklenmiş **ham**
//! yanıt gövdeleri yazar; böylece bozuk ve beklenmeyen yanıtlar da sınanır.
//! Sınanan: beş durum birbirine karışmaz; eski agent için `UNSUPPORTED` yalnız
//! o bağlantıda kalıcıdır; geçici hata aynı bağlantıda düzelir; bozuk yanıt
//! hiçbir zaman `FREE`/`RESTRICTED`/`UNSUPPORTED` olarak gösterilmez; helper
//! agent'a hiçbir yazma komutu göndermez.

use ipc_protocol::frame::{read_frame, write_frame};
use ipc_protocol::{
    decode_request, ActiveRestriction, BreakPhase, CommandType, DayUsage, ErrorCode,
    HealthCheckResult, MeasurementInfo, MeasurementSource, Payload, PolicyInfo, PolicySource,
    PolicyStatus, Request, Response, RestrictionState, RestrictionStatus, RunMode,
    ScreenTimeStatus, StorageInfo, UsageState, MAX_MESSAGE_BYTES, MAX_RESTRICTION_REMAINING_MS,
};
use std::io::{self, Read, Write};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows_session::{poll_snapshot, Client, ClientError, HelperConfig};

struct Pipe {
    tx: Sender<Vec<u8>>,
    rx: Receiver<Vec<u8>>,
    pending: Vec<u8>,
}

fn pipe_pair() -> (Pipe, Pipe) {
    let (a_tx, b_rx) = channel();
    let (b_tx, a_rx) = channel();
    let end = |tx, rx| Pipe {
        tx,
        rx,
        pending: Vec::new(),
    };
    (end(a_tx, a_rx), end(b_tx, b_rx))
}

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pending.is_empty() {
            match self.rx.recv() {
                Ok(chunk) => self.pending = chunk,
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.pending.len());
        buf[..n].copy_from_slice(&self.pending[..n]);
        self.pending.drain(..n);
        Ok(n)
    }
}

impl Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.tx
            .send(buf.to_vec())
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "peer closed"))?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

type Seen = Arc<Mutex<Vec<CommandType>>>;

/// Sahte agent: her isteği kaydeder ve betiğin **ham** yanıt gövdesini yazar.
/// `nth`: bu komutun kaçıncı isteği (1'den başlar).
fn fake_agent(
    retry_min: Duration,
    mut script: impl FnMut(&Request, usize) -> Vec<u8> + Send + 'static,
) -> (Client, Seen) {
    let (client_end, mut agent_end) = pipe_pair();
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    thread::spawn(move || {
        while let Ok(body) = read_frame(&mut agent_end, MAX_MESSAGE_BYTES) {
            let req = decode_request(&body).expect("helper geçerli istek gönderir");
            let nth = {
                let mut l = log.lock().unwrap();
                l.push(req.command);
                l.iter().filter(|c| **c == req.command).count()
            };
            if write_frame(&mut agent_end, &script(&req, nth)).is_err() {
                break;
            }
        }
    });
    let cfg = HelperConfig {
        screen_time_retry_min: retry_min,
        screen_time_retry_max: retry_min * 4,
        ..Default::default()
    };
    (Client::from_stream(Box::new(client_end), &cfg), seen)
}

const FAST: Duration = Duration::from_millis(40);
/// "Bekleme içinde" iddiası yapan testler için uzun alt sınır (BUG-013 dersi).
const SLOW: Duration = Duration::from_millis(600);

fn count(seen: &Seen, command: CommandType) -> usize {
    seen.lock()
        .unwrap()
        .iter()
        .filter(|c| **c == command)
        .count()
}

fn ok(req: &Request, payload: Payload) -> Vec<u8> {
    Response::ok(&req.message_id, payload).to_bytes()
}

fn err(req: &Request, code: ErrorCode) -> Vec<u8> {
    Response::error(Some(req.message_id.clone()), code).to_bytes()
}

/// Zarfı doğru, yükü verilen JSON olan ham yanıt.
fn raw(req: &Request, payload: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "protocol_version": 1, "message_id": req.message_id, "status": "OK",
        "timestamp_ms": 1, "payload": payload
    }))
    .unwrap()
}

fn status_of(state: RestrictionState, detail: Option<&str>) -> RestrictionStatus {
    RestrictionStatus {
        agent_epoch: Some("0a1b2c3d".into()),
        ..RestrictionStatus::inactive(state, detail, 1_793_600_000_000)
    }
}

fn restricted(remaining_ms: u64) -> RestrictionStatus {
    RestrictionStatus {
        state: RestrictionState::Restricted,
        active: Some(ActiveRestriction {
            reason: "dev_file".into(),
            request_id: 42,
            remaining_ms,
            hard_deadline_ms: 1_793_600_075_000,
        }),
        last_release_reason: Some("expired".into()),
        ..status_of(RestrictionState::Free, None)
    }
}

fn screen_time() -> ScreenTimeStatus {
    ScreenTimeStatus {
        day: "2026-12-08".into(),
        state: UsageState::Active,
        today: DayUsage::default(),
        daily_limit_secs: 7200,
        remaining_secs: 7200,
        limit_reached: false,
        break_phase: BreakPhase::Normal,
        next_break_in_secs: Some(1800),
        break_remaining_secs: None,
        notices: vec![],
        policy: PolicyInfo {
            version: 0,
            source: PolicySource::BuiltinDefault,
            status: PolicyStatus::Ok,
            daily_limit_secs: 7200,
            break_interval_secs: 1800,
            break_duration_secs: 300,
            first_warning_secs: 300,
            final_warning_secs: 60,
            idle_threshold_secs: 300,
        },
        measurement: MeasurementInfo {
            source: MeasurementSource::SessionHelper,
            last_report_age_ms: Some(10),
            unknown_reason: None,
            reporter: None,
            competing_reports: 0,
        },
        storage: StorageInfo {
            persistent: true,
            schema_version: 1,
            recovered: false,
        },
        clock_adjusted_today: false,
        computed_at_ms: 1,
        evaluation: None,
    }
}

/// Kısıtlama dışındaki komutlara olağan yanıtlar (P1.D agent'ı gibi).
fn usual(req: &Request) -> Vec<u8> {
    match req.command {
        CommandType::Ping => ok(req, Payload::Pong),
        CommandType::ReportActivity => ok(req, Payload::ActivityAck { applied: true }),
        CommandType::GetScreenTime => ok(req, Payload::ScreenTime(Box::new(screen_time()))),
        CommandType::GetStatus => ok(
            req,
            Payload::Status {
                agent_version: "0.1.0".into(),
                run_mode: RunMode::Service,
                uptime_secs: 3,
                connected_clients: 1,
            },
        ),
        CommandType::HealthCheck => ok(
            req,
            Payload::Health {
                healthy: true,
                checks: vec![HealthCheckResult {
                    name: "ipc_listener".into(),
                    ok: true,
                    detail: None,
                }],
            },
        ),
        CommandType::GetRestriction
        | CommandType::GetPolicy
        | CommandType::PreviewPolicy
        | CommandType::GetPairing
        | CommandType::StartPairing
        | CommandType::CancelPairing
        | CommandType::StartRecovery => err(req, ErrorCode::UnknownCommand),
    }
}

#[test]
fn agent_answers_are_passed_through_and_never_cached() {
    // Sırayla: özellik kapalı, hazır değil, serbest, kısıtlı (kalan süre
    // agent'ta azalıyor), süre doldu.
    let answers = vec![
        status_of(RestrictionState::Disabled, Some("not_enabled")),
        status_of(RestrictionState::Unavailable, Some("engine_not_ready")),
        status_of(RestrictionState::Free, None),
        restricted(15_000),
        restricted(13_000),
        RestrictionStatus {
            last_release_reason: Some("expired".into()),
            ..status_of(RestrictionState::Free, None)
        },
    ];
    let script = answers.clone();
    let (mut client, seen) = fake_agent(FAST, move |req, nth| match req.command {
        CommandType::GetRestriction => ok(req, Payload::Restriction(script[nth - 1].clone())),
        _ => usual(req),
    });
    for (i, want) in answers.iter().enumerate() {
        // Agent'ın yanıtı değiştirilmeden aktarılır: helper süre üretmez,
        // ileri saymaz, önceki `RESTRICTED` yanıtını yeniden kullanmaz.
        assert_eq!(&client.restriction_cycle().unwrap(), want, "adım {i}");
    }
    // Agent'ın "hazır değil" durumu hata değildir: her döngüde yeniden sorulur.
    assert_eq!(count(&seen, CommandType::GetRestriction), answers.len());
    assert!(client.restriction_supported());
}

#[test]
fn old_agent_is_unsupported_for_that_connection_only() {
    let (mut client, seen) = fake_agent(FAST, |req, _| usual(req));
    for _ in 0..10 {
        let s = client.restriction_cycle().unwrap();
        assert_eq!(s.state, RestrictionState::Unsupported);
        assert_eq!(s.active, None);
        assert_eq!(s.detail, None);
    }
    assert!(!client.restriction_supported());
    // Eski agent'ın hata bütçesi tüketilmez: komut yalnız bir kez gönderildi.
    assert_eq!(count(&seen, CommandType::GetRestriction), 1);
    // Kullanım süresi ve diğer komutlar etkilenmez.
    assert!(client.screen_time_supported());
    assert!(client.screen_time_cycle().unwrap().is_some());
    assert!(client.request(CommandType::Ping).is_ok());

    // Anlık görüntü: eski agent'la hata yok; kullanım süresi var, kısıtlama UNSUPPORTED.
    let snap = poll_snapshot(&mut client).unwrap();
    assert!(snap.screen_time.is_some());
    assert_eq!(
        snap.restriction.map(|r| r.state),
        Some(RestrictionState::Unsupported)
    );
    assert_eq!(count(&seen, CommandType::GetRestriction), 1);

    // Yeni bağlantı (agent güncellenmiş olabilir) yeniden sorar.
    let (mut client, seen) = fake_agent(FAST, |req, _| match req.command {
        CommandType::GetRestriction => ok(
            req,
            Payload::Restriction(status_of(RestrictionState::Free, None)),
        ),
        _ => usual(req),
    });
    assert_eq!(
        client.restriction_cycle().unwrap().state,
        RestrictionState::Free
    );
    assert_eq!(count(&seen, CommandType::GetRestriction), 1);
}

#[test]
fn unavailable_error_is_transient_rate_limited_and_recovers_on_the_same_connection() {
    // İlk iki sorguda UNAVAILABLE hata kodu, sonra hazır.
    let (mut client, seen) = fake_agent(SLOW, |req, nth| match req.command {
        CommandType::GetRestriction if nth <= 2 => err(req, ErrorCode::Unavailable),
        CommandType::GetRestriction => ok(req, Payload::Restriction(restricted(9_000))),
        _ => usual(req),
    });
    let first = client.restriction_cycle().unwrap();
    assert_eq!(first.state, RestrictionState::Unavailable);
    assert_eq!(first.detail.as_deref(), Some("agent_unavailable"));
    // Yoğun döngü: bekleme dolmadan yeniden sorgu gitmez; durum UNAVAILABLE
    // kalır (UNSUPPORTED veya FREE olmaz).
    for _ in 0..50 {
        let s = client.restriction_cycle().unwrap();
        assert_eq!(s.state, RestrictionState::Unavailable);
        assert_eq!(s.detail.as_deref(), Some("retry_pending"));
    }
    assert_eq!(count(&seen, CommandType::GetRestriction), 1);
    assert!(
        client.restriction_supported(),
        "UNAVAILABLE kalıcı sayılmamalı"
    );
    // Beklerken diğer sorgular akmaya devam eder.
    assert!(client.screen_time_cycle().unwrap().is_some());

    let started = Instant::now();
    let mut got = None;
    while started.elapsed() < Duration::from_secs(20) {
        let s = client.restriction_cycle().unwrap();
        if s.state == RestrictionState::Restricted {
            got = Some(s);
            break;
        }
        assert_eq!(s.state, RestrictionState::Unavailable);
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        got.expect("aynı bağlantıda durum gelmeliydi"),
        restricted(9_000)
    );
    assert_eq!(count(&seen, CommandType::GetRestriction), 3);
    // Hazır olduktan sonra bekleme sıfırlanır.
    assert_eq!(
        client.restriction_cycle().unwrap().state,
        RestrictionState::Restricted
    );
    assert_eq!(count(&seen, CommandType::GetRestriction), 4);
}

#[test]
fn damaged_or_unexpected_answers_are_contained_and_never_shown_as_a_state() {
    let mut future = serde_json::to_value(Payload::Restriction(restricted(9_000))).unwrap();
    future["snapshot_version"] = 2.into();
    let mut no_active = serde_json::to_value(Payload::Restriction(restricted(9_000))).unwrap();
    no_active.as_object_mut().unwrap().remove("active");
    let mut too_long = serde_json::to_value(Payload::Restriction(restricted(9_000))).unwrap();
    too_long["active"]["remaining_ms"] = (MAX_RESTRICTION_REMAINING_MS + 1).into();
    let mut leaking = serde_json::to_value(Payload::Restriction(restricted(9_000))).unwrap();
    leaking["active"]["reason"] = "C:\\Program Files\\KindoraDev".into();
    let mut free_with_active =
        serde_json::to_value(Payload::Restriction(restricted(9_000))).unwrap();
    free_with_active["state"] = "FREE".into();

    type Make = Box<dyn Fn(&Request) -> Vec<u8> + Send>;
    let cases: Vec<(&str, Make)> = vec![
        (
            "invalid_response",
            Box::new(|r| {
                raw(
                    r,
                    serde_json::json!({"kind": "RESTRICTION", "snapshot_version": 1, "state": "LOCKED", "computed_at_ms": 1}),
                )
            }),
        ),
        (
            "invalid_response",
            Box::new(|r| raw(r, serde_json::json!({"kind": "SOMETHING_NEW"}))),
        ),
        (
            "invalid_response",
            Box::new(|r| raw(r, serde_json::json!("RESTRICTED"))),
        ),
        (
            "invalid_response",
            Box::new(|r| raw(r, serde_json::json!({"kind": "RESTRICTION"}))),
        ),
        ("unexpected_payload", Box::new(|r| ok(r, Payload::Pong))),
        (
            "unexpected_payload",
            Box::new(|r| ok(r, Payload::ScreenTime(Box::new(screen_time())))),
        ),
        (
            "missing_payload",
            Box::new(|r| {
                serde_json::to_vec(&serde_json::json!({
                    "protocol_version": 1, "message_id": r.message_id, "status": "OK", "timestamp_ms": 1
                }))
                .unwrap()
            }),
        ),
        (
            "unsupported_snapshot_version",
            Box::new(move |r| raw(r, future.clone())),
        ),
        (
            "inconsistent_active",
            Box::new(move |r| raw(r, no_active.clone())),
        ),
        (
            "inconsistent_active",
            Box::new(move |r| raw(r, free_with_active.clone())),
        ),
        (
            "remaining_out_of_range",
            Box::new(move |r| raw(r, too_long.clone())),
        ),
        ("invalid_code", Box::new(move |r| raw(r, leaking.clone()))),
        (
            "unexpected_state",
            Box::new(|r| {
                ok(
                    r,
                    Payload::Restriction(status_of(RestrictionState::Unsupported, None)),
                )
            }),
        ),
        (
            "unexpected_error",
            Box::new(|r| err(r, ErrorCode::Internal)),
        ),
        (
            "unexpected_error",
            Box::new(|r| {
                serde_json::to_vec(&serde_json::json!({
                    "protocol_version": 1, "message_id": r.message_id, "status": "ERROR",
                    "error_code": "SOMETHING_NEW", "timestamp_ms": 1
                }))
                .unwrap()
            }),
        ),
    ];
    for (i, (want, make)) in cases.into_iter().enumerate() {
        let (mut client, seen) = fake_agent(SLOW, move |req, _| match req.command {
            CommandType::GetRestriction => make(req),
            _ => usual(req),
        });
        let s = client.restriction_cycle().unwrap();
        assert_eq!(s.state, RestrictionState::Unavailable, "durum {i} ({want})");
        assert_eq!(s.detail.as_deref(), Some(want), "durum {i}");
        assert_eq!(s.active, None, "durum {i}: bozuk yanıttan süre gösterilmez");
        assert_eq!(s.validate(), Ok(()), "durum {i}");
        // Kalıcı kapatılmaz, yoğun yeniden sorgu olmaz, bağlantı kullanılabilir.
        assert!(client.restriction_supported(), "durum {i}");
        assert_eq!(
            client.restriction_cycle().unwrap().detail.as_deref(),
            Some("retry_pending"),
            "durum {i}"
        );
        assert_eq!(count(&seen, CommandType::GetRestriction), 1, "durum {i}");
        assert!(client.request(CommandType::Ping).is_ok(), "durum {i}");
        let snap = poll_snapshot(&mut client).unwrap();
        assert!(snap.screen_time.is_some(), "durum {i}");
        assert_eq!(
            snap.restriction.map(|r| r.state),
            Some(RestrictionState::Unavailable),
            "durum {i}"
        );
    }
}

#[test]
fn envelope_damage_ends_the_connection_instead_of_guessing() {
    // JSON olmayan gövde.
    let (mut client, _) = fake_agent(FAST, |req, _| match req.command {
        CommandType::GetRestriction => b"\xff\xfe not json".to_vec(),
        _ => usual(req),
    });
    assert!(matches!(
        client.restriction_cycle(),
        Err(ClientError::Protocol(_))
    ));
    assert!(client.restriction_supported());

    // Başka bir isteğe ait yanıt (akış eşlemesi bozuk).
    let (mut client, _) = fake_agent(FAST, |req, _| match req.command {
        CommandType::GetRestriction => Response::ok(
            "someone-else",
            Payload::Restriction(status_of(RestrictionState::Free, None)),
        )
        .to_bytes(),
        _ => usual(req),
    });
    match client.restriction_cycle() {
        Err(ClientError::Protocol(e)) => assert!(e.contains("message_id"), "{e}"),
        other => panic!("protokol hatası bekleniyordu: {other:?}"),
    }

    // Kimliksiz yanıt da kabul edilmez.
    let (mut client, _) = fake_agent(FAST, |req, _| match req.command {
        CommandType::GetRestriction => {
            serde_json::to_vec(&serde_json::json!({"payload": {"kind": "RESTRICTION"}})).unwrap()
        }
        _ => usual(req),
    });
    assert!(matches!(
        client.restriction_cycle(),
        Err(ClientError::Protocol(_))
    ));

    // Agent yetkisiz derse: yetkisiz (durum uydurulmaz).
    let (mut client, _) = fake_agent(FAST, |_, _| {
        Response::error(None, ErrorCode::Unauthorized).to_bytes()
    });
    assert!(matches!(
        client.restriction_cycle(),
        Err(ClientError::Unauthorized)
    ));

    // Bağlantı kesintisi mevcut yeniden bağlanma mekanizmasına bırakılır.
    let (client_end, agent_end) = pipe_pair();
    drop(agent_end);
    let mut client = Client::from_stream(Box::new(client_end), &HelperConfig::default());
    assert!(matches!(
        client.restriction_cycle(),
        Err(ClientError::ConnectionClosed | ClientError::Io(_))
    ));
}

#[test]
fn snapshot_polling_only_reads_and_does_not_disturb_screen_time() {
    let (mut client, seen) = fake_agent(FAST, |req, nth| match req.command {
        CommandType::GetRestriction => ok(
            req,
            Payload::Restriction(restricted(20_000 - 2_000 * nth as u64)),
        ),
        _ => usual(req),
    });
    for round in 1..=5u64 {
        let snap = poll_snapshot(&mut client).unwrap();
        assert!(snap.screen_time.is_some());
        assert!(snap.healthy);
        let r = snap.restriction.expect("yeni helper her zaman durum ekler");
        assert_eq!(r.state, RestrictionState::Restricted);
        // Kalan süre her seferinde agent'ın yeni yanıtıdır.
        assert_eq!(r.active.unwrap().remaining_ms, 20_000 - 2_000 * round);
    }
    // Döngü başına her komuttan tam bir tane; yeni komut yalnız GET_RESTRICTION.
    let seen = seen.lock().unwrap();
    // Köprü politika komutlarını (P2.A) hiç göndermez: çocuk arayüzünün
    // köprüsünde politika okuma, önizleme ya da yazma yoktur.
    let never = [
        CommandType::Ping,
        CommandType::GetPolicy,
        CommandType::PreviewPolicy,
        // P2.B: eşleştirme ayrı, tek seferlik komutlarla yürür.
        CommandType::GetPairing,
        CommandType::StartPairing,
        CommandType::CancelPairing,
        CommandType::StartRecovery,
    ];
    for c in CommandType::ALL {
        let expected = if never.contains(&c) { 0 } else { 5 };
        assert_eq!(seen.iter().filter(|s| **s == c).count(), expected, "{c:?}");
    }
    assert_eq!(seen.len(), 25);
}
