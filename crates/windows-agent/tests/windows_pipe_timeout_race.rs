//! OBS-014 — taşıma yarışının **gerçek bağlantı kodundaki** sonucu (süreç içi,
//! benzersiz boru adı, gerçek `serve_connection`).
//!
//! Ham yarış `ipc-protocol/tests/windows_pipe_timeout_race.rs` içinde ölçülür.
//! Burada aynı yarışın bir Kindora bağlantısında neye yol açtığı gösterilir:
//! agent bir isteğin 4 baytlık uzunluk başlığını kaybederse sonraki baytları
//! başlık sanar, `MESSAGE_TOO_LARGE` yanıtlayıp bağlantıyı kapatır; helper bunu
//! kendiliğinden kopma olarak görür ve yeniden bağlanır.
//!
//! Agent'ın yoklama aralığı burada sıfırdır (üretimde 500 ms); mekanizma aynı,
//! sıklık artırılmıştır. Düzeltilmemiş taşımada test BAŞARISIZ olur.
#![cfg(windows)]

use agent_core::auth::{Authorizer, DenyReason};
use agent_core::connection::{serve_connection, ConnectionOutcome};
use agent_core::{AgentState, ConnectionLimits};
use ipc_protocol::frame::{read_frame, write_frame};
use ipc_protocol::transport::windows_pipe::{connect_named, PipeServer};
use ipc_protocol::transport::PeerIdentity;
use ipc_protocol::{decode_response, CommandType, Payload, Request, RunMode};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

struct AllowAll;
impl Authorizer for AllowAll {
    fn authorize(&self, _peer: &PeerIdentity) -> Result<(), DenyReason> {
        Ok(())
    }
}

#[test]
#[ignore = "OBS-014: bilinen taşıma kusurunu yeniden üretir; düzeltme ayrı onay bekliyor"]
fn a_request_arriving_during_the_agent_read_timeout_does_not_break_the_connection() {
    let name = format!(r"\\.\pipe\kindora-race-conn-{}", std::process::id());
    let shutdown = Arc::new(AtomicBool::new(false));
    let (flag, server_name) = (shutdown.clone(), name.clone());
    let server = thread::spawn(move || {
        let mut srv = PipeServer::with_name(&server_name).expect("server");
        // Yoklama aralığı sıfır: her boş okuma zaman aşımı + iptal ile biter.
        let (mut stream, peer) = srv
            .accept(Duration::ZERO, &flag)
            .expect("accept")
            .expect("client");
        let state = AgentState::new(RunMode::Console);
        serve_connection(
            &mut stream,
            &peer,
            &state,
            &AllowAll,
            &ConnectionLimits::default(),
            &flag,
        )
    });

    let started = Instant::now();
    let mut client = loop {
        match connect_named(&name, Duration::from_secs(2), Duration::from_secs(3)) {
            Ok(c) => break c,
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && started.elapsed() < Duration::from_secs(5) =>
            {
                thread::sleep(Duration::from_millis(10))
            }
            Err(e) => panic!("connect: {e}"),
        }
    };

    let requests = 5_000u32;
    let mut failure: Option<String> = None;
    let mut answered = 0u32;
    for i in 0..requests {
        let id = format!("r-{i}");
        let body = serde_json::to_vec(&Request::new(id.clone(), CommandType::Ping)).unwrap();
        if let Err(e) = write_frame(&mut client, &body) {
            failure = Some(format!("istek {i}: yazma hatası: {e}"));
            break;
        }
        let reply = match read_frame(&mut client, 1 << 20) {
            Ok(b) => b,
            Err(e) => {
                failure = Some(format!("istek {i}: yanıt okunamadı: {e}"));
                break;
            }
        };
        let resp = decode_response(&reply).expect("yanıt çözülemedi");
        if resp.message_id.as_deref() != Some(id.as_str()) || resp.payload != Some(Payload::Pong) {
            // Helper bu yanıtı "protocol: response message_id mismatch" sayar
            // ve bağlantıyı yeniler.
            failure = Some(format!(
                "istek {i}: beklenmeyen yanıt: message_id={:?} error={:?}",
                resp.message_id, resp.error_code
            ));
            break;
        }
        answered += 1;
        let pause = Duration::from_micros(u64::from(i % 7) * 20);
        let t = Instant::now();
        while t.elapsed() < pause {
            std::hint::spin_loop();
        }
    }
    drop(client);
    let report = server.join().expect("server thread");
    println!(
        "MEASURE: requests={requests} answered={answered} agent_outcome={:?} agent_requests={} agent_errors={} client_failure={:?}",
        report.outcome, report.requests, report.errors, failure
    );
    assert_eq!(
        failure, None,
        "bağlantı kendiliğinden bozuldu (OBS-014 yarışı)"
    );
    assert_eq!(report.outcome, ConnectionOutcome::PeerClosed);
    assert_eq!(report.requests, u64::from(requests));
}
