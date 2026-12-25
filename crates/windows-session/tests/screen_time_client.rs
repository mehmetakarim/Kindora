//! BUG-012 — kullanım süresi yanıtlarının sınıflandırılması.
//!
//! Sahte bir agent (bellek içi akış, gerçek çerçeveleme ve mesaj biçimi)
//! betiklenmiş yanıtlar verir. Sınanan: `UNAVAILABLE` geçicidir ve aynı
//! bağlantıda yeniden sorulur; `UNKNOWN_COMMAND` kalıcıdır; beklenmeyen yanıt
//! hatadır ve desteği sessizce kapatmaz; yeniden denemeler sınırlıdır.

use ipc_protocol::frame::{read_frame, write_frame};
use ipc_protocol::{
    decode_request, BreakPhase, CommandType, DayUsage, ErrorCode, MeasurementInfo,
    MeasurementSource, Payload, PolicyInfo, PolicySource, PolicyStatus, Request, Response,
    ScreenTimeStatus, StorageInfo, UsageState, MAX_MESSAGE_BYTES,
};
use std::io::{self, Read, Write};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use windows_session::{Client, ClientError, HelperConfig, ReportOutcome};

/// Bellek içi çift yönlü akışın bir ucu.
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
                Err(_) => return Ok(0), // karşı uç kapandı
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

/// Betiklenmiş sahte agent: her isteği kaydeder ve `script`'in yanıtını yazar.
fn fake_agent(
    script: impl FnMut(&Request, usize) -> Response + Send + 'static,
) -> (Client, Seen, HelperConfig) {
    fake_agent_with(
        Duration::from_millis(40),
        Duration::from_millis(160),
        script,
    )
}

/// Bekleme sınırları verilen sahte agent. "Hemen ardından" iddiası yapan
/// testler, yük altında yanlış başarısız olmamak için uzun alt sınır kullanır.
fn fake_agent_with(
    retry_min: Duration,
    retry_max: Duration,
    mut script: impl FnMut(&Request, usize) -> Response + Send + 'static,
) -> (Client, Seen, HelperConfig) {
    let (client_end, mut agent_end) = pipe_pair();
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    thread::spawn(move || {
        while let Ok(body) = read_frame(&mut agent_end, MAX_MESSAGE_BYTES) {
            let req = decode_request(&body).expect("istemci geçerli istek gönderir");
            let nth = {
                let mut l = log.lock().unwrap();
                l.push(req.command);
                l.iter().filter(|c| **c == req.command).count()
            };
            let resp = script(&req, nth);
            if write_frame(&mut agent_end, &resp.to_bytes()).is_err() {
                break;
            }
        }
    });
    let cfg = HelperConfig {
        screen_time_retry_min: retry_min,
        screen_time_retry_max: retry_max,
        ..Default::default()
    };
    (Client::from_stream(Box::new(client_end), &cfg), seen, cfg)
}

fn count(seen: &Seen, command: CommandType) -> usize {
    seen.lock()
        .unwrap()
        .iter()
        .filter(|c| **c == command)
        .count()
}

fn status() -> ScreenTimeStatus {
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

fn ok(req: &Request, payload: Payload) -> Response {
    Response::ok(&req.message_id, payload)
}

fn err(req: &Request, code: ErrorCode) -> Response {
    Response::error(Some(req.message_id.clone()), code)
}

fn ack(req: &Request) -> Response {
    ok(req, Payload::ActivityAck { applied: true })
}

#[test]
fn unavailable_is_transient_and_the_same_connection_recovers() {
    // Motor ilk iki sorguda hazır değil (agent başlangıcı), sonra hazır.
    let (mut client, seen, cfg) = fake_agent(|req, nth| match req.command {
        CommandType::ReportActivity => ack(req),
        CommandType::GetScreenTime if nth <= 2 => err(req, ErrorCode::Unavailable),
        CommandType::GetScreenTime => ok(req, Payload::ScreenTime(Box::new(status()))),
        _ => ok(req, Payload::Pong),
    });

    assert_eq!(client.screen_time_cycle().unwrap(), None);
    assert!(
        client.screen_time_supported(),
        "UNAVAILABLE desteği kalıcı kapatmamalı (BUG-012)"
    );
    let mut got = None;
    for _ in 0..40 {
        thread::sleep(cfg.screen_time_retry_min);
        if let Some(s) = client.screen_time_cycle().unwrap() {
            got = Some(s);
            break;
        }
    }
    let got = got.expect("aynı bağlantıda kullanım süresi gelmeliydi");
    assert_eq!(got.daily_limit_secs, 7200);
    assert_eq!(count(&seen, CommandType::GetScreenTime), 3);
    assert!(client.screen_time_supported());
    // Hazır olduktan sonra her döngü doğrudan yanıt alır (bekleme sıfırlandı).
    assert!(client.screen_time_cycle().unwrap().is_some());
    assert!(client.screen_time_cycle().unwrap().is_some());
    assert_eq!(count(&seen, CommandType::GetScreenTime), 5);
}

#[test]
fn retries_are_rate_limited_and_reports_keep_flowing() {
    // Motor hiç hazır olmuyor: yeniden denemeler artan beklemeyle seyrekleşir.
    let (mut client, seen, cfg) = fake_agent(|req, _| match req.command {
        CommandType::ReportActivity => ack(req),
        _ => err(req, ErrorCode::Unavailable),
    });
    // Art arda 50 döngü (yoğun döngü benzetimi): yalnız ilk sorgu gider.
    for _ in 0..50 {
        assert_eq!(client.screen_time_cycle().unwrap(), None);
    }
    assert_eq!(
        count(&seen, CommandType::GetScreenTime),
        1,
        "bekleme süresi dolmadan yeniden sorgu gönderildi"
    );
    // Durum sorgusu beklerken etkinlik raporu her döngüde gitmeye devam eder.
    assert_eq!(count(&seen, CommandType::ReportActivity), 50);

    // Bekleme: 40 → 80 → 160 → 160 ms. 700 ms'de en çok 6 sorgu, en az 3.
    let started = std::time::Instant::now();
    while started.elapsed() < Duration::from_millis(700) {
        client.screen_time_cycle().unwrap();
        thread::sleep(Duration::from_millis(5));
    }
    let queries = count(&seen, CommandType::GetScreenTime);
    assert!((3..=7).contains(&queries), "{queries} sorgu");
    assert!(cfg.screen_time_retry_max >= cfg.screen_time_retry_min);
    assert!(client.screen_time_supported());
}

#[test]
fn unknown_command_is_permanent_for_old_agents() {
    // P1.A/P1.B agent'ı: REPORT_ACTIVITY tanınmıyor.
    let (mut client, seen, _) = fake_agent(|req, _| match req.command {
        CommandType::ReportActivity | CommandType::GetScreenTime => {
            err(req, ErrorCode::UnknownCommand)
        }
        _ => ok(req, Payload::Pong),
    });
    assert_eq!(client.screen_time_cycle().unwrap(), None);
    assert!(!client.screen_time_supported());
    for _ in 0..10 {
        assert_eq!(client.screen_time_cycle().unwrap(), None);
        assert_eq!(client.report_cycle().unwrap(), ReportOutcome::Unsupported);
    }
    // Eski agent'ın hata bütçesi tüketilmez: komut yalnız bir kez gönderildi.
    assert_eq!(count(&seen, CommandType::ReportActivity), 1);
    assert_eq!(count(&seen, CommandType::GetScreenTime), 0);
    // Diğer komutlar çalışmaya devam eder.
    assert!(client.request(CommandType::Ping).is_ok());

    // Raporu tanıyan ama durumu tanımayan agent: durum sorgusu kalıcı kapanır.
    let (mut client, seen, _) = fake_agent(|req, _| match req.command {
        CommandType::ReportActivity => ack(req),
        _ => err(req, ErrorCode::UnknownCommand),
    });
    assert_eq!(client.screen_time_cycle().unwrap(), None);
    assert!(!client.screen_time_supported());
    assert_eq!(client.screen_time_cycle().unwrap(), None);
    assert_eq!(count(&seen, CommandType::GetScreenTime), 1);
}

#[test]
fn engine_absent_defers_the_report_without_disabling_support() {
    // Motoru hiç olmayan agent: REPORT_ACTIVITY de UNAVAILABLE döner.
    // Alt sınır 500 ms: ikinci çağrının "bekleme içinde" olması yük altındaki
    // zamanlamaya bağlı kalmasın (40 ms ile aralıklı başarısız oluyordu).
    let (mut client, seen, cfg) = fake_agent_with(
        Duration::from_millis(500),
        Duration::from_millis(2000),
        |req, _| err(req, ErrorCode::Unavailable),
    );
    assert_eq!(client.report_cycle().unwrap(), ReportOutcome::NotReady);
    assert_eq!(client.report_cycle().unwrap(), ReportOutcome::Deferred);
    assert_eq!(client.screen_time_cycle().unwrap(), None);
    assert!(client.screen_time_supported());
    assert_eq!(count(&seen, CommandType::ReportActivity), 1);
    assert_eq!(
        count(&seen, CommandType::GetScreenTime),
        0,
        "motor yokken durum sorulmaz"
    );
    thread::sleep(cfg.screen_time_retry_min + Duration::from_millis(20));
    assert_eq!(client.report_cycle().unwrap(), ReportOutcome::NotReady);
    assert_eq!(count(&seen, CommandType::ReportActivity), 2);
}

#[test]
fn unexpected_replies_are_errors_and_do_not_silently_disable_support() {
    // Beklenmeyen hata kodu.
    let (mut client, _, _) = fake_agent(|req, _| err(req, ErrorCode::Internal));
    match client.screen_time_cycle() {
        Err(ClientError::Protocol(e)) => assert!(e.contains("REPORT_ACTIVITY"), "{e}"),
        other => panic!("protokol hatası bekleniyordu: {other:?}"),
    }
    assert!(client.screen_time_supported());

    // Beklenmeyen yük (durum yerine PONG).
    let (mut client, _, _) = fake_agent(|req, _| match req.command {
        CommandType::ReportActivity => ack(req),
        _ => ok(req, Payload::Pong),
    });
    match client.screen_time_cycle() {
        Err(ClientError::Protocol(e)) => assert!(e.contains("GET_SCREEN_TIME"), "{e}"),
        other => panic!("protokol hatası bekleniyordu: {other:?}"),
    }
    assert!(client.screen_time_supported());

    // Rapora beklenmeyen yük.
    let (mut client, _, _) = fake_agent(|req, _| ok(req, Payload::Pong));
    assert!(matches!(
        client.report_cycle(),
        Err(ClientError::Protocol(_))
    ));
    assert!(client.screen_time_supported());

    // Bağlantı kesintisi mevcut yeniden bağlanma mekanizmasına bırakılır.
    let (client_end, agent_end) = pipe_pair();
    drop(agent_end);
    let mut client = Client::from_stream(Box::new(client_end), &HelperConfig::default());
    assert!(matches!(
        client.screen_time_cycle(),
        Err(ClientError::ConnectionClosed | ClientError::Io(_))
    ));
    assert!(client.screen_time_supported());
}
