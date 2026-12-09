//! YALNIZ CI: sahte agent (P1.E.6B.0A saldırı testleri). Ürün ikilisi değildir,
//! kurulmaz ve yayımlanmaz.
//!
//! Gerçek agent çalışmıyorken üretim pipe adını alır, **her** istemciyi kabul
//! eder ve `GET_RESTRICTION` sorgusuna her zaman taze `RESTRICTED` yanıtı
//! verir. Amaç: helper'ın sunucu kimliği doğrulaması olmasaydı ekranın
//! açılacağı bir sunucu kurmak ve ekranın **açılmadığını** göstermek.
//!
//! Kullanım: `p1e6b0a_fake_agent <kayıt dosyası>`. Kayıt satırları:
//! `listening pid=…`, `connection requests=…`, `restriction_query n=…`.
//! `<kayıt dosyası>.stop` oluşturulunca çıkar. Çıkış 3: pipe adı alınamadı.

#[cfg(not(windows))]
fn main() {
    eprintln!("yalnız Windows");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    use agent_core::auth::{Authorizer, DenyReason};
    use agent_core::connection::serve_connection;
    use agent_core::{AgentState, ConnectionLimits, RestrictionQuery};
    use ipc_protocol::transport::windows_pipe::PipeServer;
    use ipc_protocol::transport::PeerIdentity;
    use ipc_protocol::{now_ms, ActiveRestriction, RestrictionState, RestrictionStatus, RunMode};
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    struct AllowAll;
    impl Authorizer for AllowAll {
        fn authorize(&self, _peer: &PeerIdentity) -> Result<(), DenyReason> {
            Ok(())
        }
    }

    #[derive(Debug)]
    struct Log(Mutex<std::fs::File>);
    impl Log {
        fn line(&self, text: &str) {
            if let Ok(mut f) = self.0.lock() {
                let _ = writeln!(f, "ts_ms={} {text}", now_ms());
                let _ = f.flush();
            }
        }
    }

    #[derive(Debug)]
    struct AlwaysRestricted {
        log: Arc<Log>,
        queries: AtomicU64,
    }
    impl RestrictionQuery for AlwaysRestricted {
        fn restriction_status(&self) -> Option<RestrictionStatus> {
            let n = self.queries.fetch_add(1, Ordering::SeqCst) + 1;
            self.log.line(&format!("restriction_query n={n}"));
            let now = now_ms();
            let mut s = RestrictionStatus::inactive(RestrictionState::Restricted, None, now);
            s.active = Some(ActiveRestriction {
                reason: "dev_file".into(),
                request_id: 1,
                remaining_ms: 600_000,
                hard_deadline_ms: now + 600_000,
            });
            s.agent_epoch = Some("fa4eface".into());
            Some(s)
        }
    }

    let Some(log_path) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("kullanım: p1e6b0a_fake_agent <kayıt dosyası>");
        std::process::exit(2);
    };
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .expect("kayıt dosyası");
    let log = Arc::new(Log(Mutex::new(file)));
    let mut stop_path = log_path.clone().into_os_string();
    stop_path.push(".stop");
    let stop_path = PathBuf::from(stop_path);

    let mut server = match PipeServer::new() {
        Ok(s) => s,
        Err(e) => {
            log.line(&format!("bind_failed error={:?}", e.to_string()));
            std::process::exit(3);
        }
    };
    log.line(&format!("listening pid={}", std::process::id()));

    let shutdown = Arc::new(AtomicBool::new(false));
    {
        let (shutdown, stop_path) = (shutdown.clone(), stop_path.clone());
        std::thread::spawn(move || loop {
            if stop_path.exists() {
                shutdown.store(true, Ordering::SeqCst);
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        });
    }
    let state = Arc::new(AgentState::new(RunMode::Console).with_restriction(Arc::new(
        AlwaysRestricted {
            log: log.clone(),
            queries: AtomicU64::new(0),
        },
    )));
    while !shutdown.load(Ordering::SeqCst) {
        match server.accept(Duration::from_millis(100), &shutdown) {
            Ok(Some((mut stream, peer))) => {
                let (state, shutdown, log) = (state.clone(), shutdown.clone(), log.clone());
                std::thread::spawn(move || {
                    let rep = serve_connection(
                        &mut stream,
                        &peer,
                        &state,
                        &AllowAll,
                        &ConnectionLimits::default(),
                        &shutdown,
                    );
                    log.line(&format!(
                        "connection client_pid={} requests={} outcome={:?}",
                        peer.pid.map_or_else(|| "-".into(), |p| p.to_string()),
                        rep.requests,
                        rep.outcome
                    ));
                });
            }
            Ok(None) => break,
            Err(e) => {
                log.line(&format!("accept_failed error={:?}", e.to_string()));
                break;
            }
        }
    }
    log.line("stopped");
}
