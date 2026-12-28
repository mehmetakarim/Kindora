//! Agent'ta bulut eşleştirmesi (P2.B, ADR-0019): ayar, ağ ve iş parçacığı.
//!
//! - **Varsayılan kapalı.** Servis yalnız kendi klasöründeki, yalnız
//!   yöneticinin yazabildiği `kindora-cloud.json` dosyasıyla etkinleşir
//!   ([`restriction_control::load_bytes`]). Dosya yoksa iş parçacığı bile açılmaz.
//! - Kod istenmemiş, eşleştirilmemiş cihaz ağa **çıkmaz**.
//! - HTTPS zorunludur ve sertifika işletim sistemince doğrulanır. Geri döngüde
//!   (127.0.0.1) http yalnız ayarda açıkça istenirse kullanılır (DEV/CI).
//! - Kendi iş parçacığı ve kendi veritabanı vardır; ağ sorunu ölçümü, yerel
//!   kuralları ve IPC'yi bekletmez. Sunucudan gelen hiçbir şey uygulanmaz.
//! - Cihazdaki sahiplik onayı (P2.C, ADR-0020) yalnız agent klasöründeki, yalnız
//!   yöneticinin yazabildiği dosyadan okunur; IPC'de onay komutu yoktur. Dosya
//!   yalnız onay beklenirken yoklanır.

mod keys;
#[cfg(windows)]
mod keys_cng;

use crate::{log, platform};
use agent_core::{PairingService, AGENT_VERSION};
use device_cloud::machine::{CloudConfig, CloudMachine};
use device_cloud::protocol::{is_display_name, MAX_REPLY_BYTES};
use device_cloud::store::CloudStore;
use device_cloud::{HttpReply, Offline, Transport};
use ipc_protocol::transport::AccountKind;
use ipc_protocol::{
    now_ms, OwnershipApproval, PairingPhase, PairingStatus, RecoveryPhase, RecoveryStatus,
    MAX_OWNERSHIP_APPROVAL_BYTES, OWNERSHIP_APPROVAL_FILE_NAME,
};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const CLOUD_CONFIG_FILE: &str = "kindora-cloud.json";
const MAX_CONFIG_BYTES: usize = 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const LOOP_EVERY: Duration = Duration::from_millis(250);

/// Bulut ayarının nereden okunacağı.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloudSetup {
    Disabled,
    /// Servis: agent klasöründeki güvenilir dosya.
    BesideExe,
    /// Yalnız konsol (DEV/CI): güven denetimi yapılmayan dosya.
    DevFile(PathBuf),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    version: u32,
    /// Supabase proje adresi (yol içermez).
    server_url: String,
    #[serde(default)]
    dev_allow_loopback_http: bool,
}

/// Adresi doğrular ve sondaki `/` olmadan döndürür.
fn parse_config(bytes: &[u8]) -> Result<String, &'static str> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let c: ConfigFile = serde_json::from_slice(bytes).map_err(|_| "cloud_config_invalid")?;
    if c.version != 1 {
        return Err("cloud_config_unsupported_version");
    }
    let url = c.server_url.strip_suffix('/').unwrap_or(&c.server_url);
    let host = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
        (Some(h), _) => h,
        (_, Some(h)) => {
            let port = h.strip_prefix("127.0.0.1:");
            if !c.dev_allow_loopback_http || port.is_none_or(|p| p.parse::<u16>().is_err()) {
                return Err("cloud_config_insecure_url");
            }
            h
        }
        _ => return Err("cloud_config_insecure_url"),
    };
    // Kullanıcı bilgisi, yol, sorgu veya parça kabul edilmez.
    let valid = !host.is_empty()
        && host.len() <= 253
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b));
    if valid {
        Ok(url.to_owned())
    } else {
        Err("cloud_config_invalid_url")
    }
}

fn load_config(setup: &CloudSetup) -> Result<Option<String>, &'static str> {
    let bytes = match setup {
        CloudSetup::Disabled => None,
        CloudSetup::BesideExe => {
            let dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                .ok_or("cloud_config_dir_unknown")?;
            restriction_control::load_bytes(&dir, CLOUD_CONFIG_FILE, MAX_CONFIG_BYTES).map_err(
                |e| {
                    log::event("cloud_config_rejected", &[("code", e.code().to_string())]);
                    "cloud_config_untrusted"
                },
            )?
        }
        CloudSetup::DevFile(p) => Some(std::fs::read(p).map_err(|_| "cloud_config_unreadable")?),
    };
    bytes.map(|b| parse_config(&b)).transpose()
}

/// Onay dosyası. `Ok(None)`: henüz yok. `Err`: var ama kullanılamaz.
fn load_approval(setup: &CloudSetup) -> Result<Option<OwnershipApproval>, &'static str> {
    let bytes = match setup {
        CloudSetup::Disabled => None,
        CloudSetup::BesideExe => {
            let dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                .ok_or("approval_unavailable")?;
            restriction_control::load_bytes(
                &dir,
                OWNERSHIP_APPROVAL_FILE_NAME,
                MAX_OWNERSHIP_APPROVAL_BYTES,
            )
            .map_err(|_| "approval_untrusted")?
        }
        // Yalnız konsol (DEV/CI): ayar dosyasının yanında, güven denetimi yok.
        CloudSetup::DevFile(p) => {
            std::fs::read(p.with_file_name(OWNERSHIP_APPROVAL_FILE_NAME)).ok()
        }
    };
    bytes.map(|b| OwnershipApproval::parse(&b)).transpose()
}

struct HttpTransport {
    agent: ureq::Agent,
    base: String,
}

impl HttpTransport {
    fn new(server: &str) -> Self {
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        let tls = TlsConfig::builder()
            .provider(TlsProvider::NativeTls)
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .http_status_as_error(false)
            // İmzalı istek başka adrese yönlendirilmez.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .proxy(None)
            .user_agent("kindora-agent")
            .build()
            .new_agent();
        HttpTransport {
            agent,
            base: format!("{server}/functions/v1/device/"),
        }
    }
}

impl Transport for HttpTransport {
    fn post(
        &self,
        action: &str,
        headers: &[(&'static str, String)],
        body: &[u8],
    ) -> Result<HttpReply, Offline> {
        let mut req = self
            .agent
            .post(format!("{}{action}", self.base))
            .header("content-type", "application/json");
        for (k, v) in headers {
            req = req.header(*k, v);
        }
        let mut res = req.send(body).map_err(|_| Offline)?;
        let status = res.status().as_u16();
        let body = res
            .body_mut()
            .with_config()
            .limit(MAX_REPLY_BYTES as u64 + 1)
            .read_to_vec()
            .map_err(|_| Offline)?;
        Ok(HttpReply { status, body })
    }
}

fn random_nonce() -> Option<[u8; 16]> {
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&platform::random_u64()?.to_le_bytes());
    out[8..].copy_from_slice(&platform::random_u64()?.to_le_bytes());
    Some(out)
}

/// Ebeveynin tanıyacağı ad. Windows bilgisayar adı; ebeveyn onayda değiştirebilir.
fn device_name() -> String {
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    #[cfg(not(windows))]
    let name = "Kindora DEV".to_owned();
    if is_display_name(&name) {
        name
    } else {
        "Windows bilgisayarı".to_owned()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Start(AccountKind),
    Cancel,
    Recover(AccountKind),
}

#[derive(Debug)]
struct Shared {
    status: PairingStatus,
    pending: Option<Command>,
    last_start: Option<Instant>,
    last_recovery: Option<Instant>,
}

/// IPC'nin gördüğü yüz: durum anlık görüntüsü ve istek kutusu. Ağ beklemez.
#[derive(Debug)]
pub struct CloudRuntime {
    shared: Mutex<Shared>,
}

const START_GAP: Duration = Duration::from_secs(5);
const APPROVAL_POLL: Duration = Duration::from_secs(2);
const RECOVERY_STARTING: RecoveryStatus = RecoveryStatus {
    phase: RecoveryPhase::Starting,
    code: None,
    expires_in_secs: None,
    owner_hint: None,
};

impl CloudRuntime {
    fn new(status: PairingStatus) -> Self {
        CloudRuntime {
            shared: Mutex::new(Shared {
                status,
                pending: None,
                last_start: None,
                last_recovery: None,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn answer(s: &Shared, result: &str) -> PairingStatus {
        PairingStatus {
            request_result: Some(result.to_owned()),
            ..s.status.clone()
        }
    }

    fn publish(&self, status: PairingStatus) {
        let mut s = self.lock();
        s.status = status;
        // Komut bu görüntüden sonra geldiyse arayüz onu görmeye devam etmeli.
        match s.pending {
            Some(Command::Start(_)) => {
                s.status = PairingStatus::inactive(PairingPhase::Starting, None);
            }
            Some(Command::Recover(_)) if s.status.phase == PairingPhase::Paired => {
                s.status.recovery = Some(RECOVERY_STARTING);
            }
            _ => {}
        }
    }
}

impl PairingService for CloudRuntime {
    fn pairing_status(&self) -> PairingStatus {
        self.lock().status.clone()
    }

    fn start_pairing(&self, account: AccountKind) -> PairingStatus {
        let mut s = self.lock();
        let result = match s.status.phase {
            PairingPhase::Disabled | PairingPhase::Unavailable => "not_available",
            PairingPhase::Paired => "already_paired",
            // Güvenli ret: ağa çıkılmaz, kod istenmez.
            _ if CloudMachine::account_problem(account).is_some() => {
                CloudMachine::account_problem(account).unwrap_or_default()
            }
            _ if s.pending.is_some() || s.last_start.is_some_and(|t| t.elapsed() < START_GAP) => {
                "throttled"
            }
            _ => {
                s.pending = Some(Command::Start(account));
                s.last_start = Some(Instant::now());
                s.status = PairingStatus::inactive(PairingPhase::Starting, None);
                "accepted"
            }
        };
        Self::answer(&s, result)
    }

    fn cancel_pairing(&self) -> PairingStatus {
        let mut s = self.lock();
        let result = match s.status.phase {
            PairingPhase::Starting | PairingPhase::Pending | PairingPhase::Claimed => {
                s.pending = Some(Command::Cancel);
                "accepted"
            }
            PairingPhase::Disabled | PairingPhase::Unavailable => "not_available",
            _ => "not_pending",
        };
        Self::answer(&s, result)
    }

    fn start_recovery(&self, account: AccountKind) -> PairingStatus {
        let mut s = self.lock();
        let phase = s.status.recovery.as_ref().map(|r| r.phase);
        let result = match s.status.phase {
            PairingPhase::Disabled | PairingPhase::Unavailable => "not_available",
            PairingPhase::Paired if phase == Some(RecoveryPhase::Reviewing) => "recovery_open",
            PairingPhase::Paired
                if s.pending.is_some()
                    || s.last_recovery.is_some_and(|t| t.elapsed() < START_GAP) =>
            {
                "throttled"
            }
            PairingPhase::Paired => {
                s.pending = Some(Command::Recover(account));
                s.last_recovery = Some(Instant::now());
                s.status.recovery = Some(RECOVERY_STARTING);
                "accepted"
            }
            _ => "not_paired",
        };
        Self::answer(&s, result)
    }
}

fn open(server: String, data_dir: Option<PathBuf>) -> Result<CloudMachine, &'static str> {
    let dir = data_dir.ok_or("no_persistent_store")?;
    platform::prepare_data_dir(&dir).map_err(|_| "data_dir_unavailable")?;
    let store = CloudStore::open(&dir).map_err(|e| e.0)?;
    let transport = HttpTransport::new(&server);
    let cfg = CloudConfig {
        server,
        platform: if cfg!(windows) { "windows" } else { "dev" },
        agent_version: AGENT_VERSION.to_owned(),
        device_name: device_name(),
    };
    CloudMachine::new(
        cfg,
        store,
        keys::open(&dir),
        Box::new(transport),
        random_nonce,
    )
    .map_err(|e| e.0)
}

/// Bulut ayarı yoksa `None` döner: iş parçacığı ve ağ erişimi yoktur.
pub fn start(
    setup: CloudSetup,
    data_dir: Option<PathBuf>,
    shutdown: Arc<AtomicBool>,
) -> (Option<Arc<CloudRuntime>>, Option<JoinHandle<()>>) {
    let server = match load_config(&setup) {
        Ok(None) => return (None, None),
        Ok(Some(s)) => Ok(s),
        Err(e) => Err(e),
    };
    let mut machine = match server.and_then(|s| open(s, data_dir)) {
        Ok(m) => m,
        Err(code) => {
            // Yerel özellikler etkilenmez; yalnız eşleştirme kullanılamaz.
            log::event("cloud_unavailable", &[("code", code.into())]);
            let status = PairingStatus::inactive(PairingPhase::Unavailable, Some(code));
            return (Some(Arc::new(CloudRuntime::new(status))), None);
        }
    };
    let rt = Arc::new(CloudRuntime::new(machine.status(now_ms())));
    let thread_rt = rt.clone();
    let handle = thread::spawn(move || {
        let epoch = Instant::now();
        let mut approval_checked: Option<Instant> = None;
        while !shutdown.load(Ordering::SeqCst) {
            let mono = epoch.elapsed().as_millis() as u64;
            let command = thread_rt.lock().pending.take();
            match command {
                Some(Command::Start(account)) => {
                    machine.request_start(mono, account);
                }
                Some(Command::Cancel) => {
                    machine.request_cancel(now_ms());
                }
                Some(Command::Recover(account)) => {
                    machine.request_recovery(mono, account);
                }
                None => {}
            }
            if command.is_some() {
                thread_rt.publish(machine.status(now_ms()));
            }
            if machine.wants_approval().is_some()
                && approval_checked.is_none_or(|t| t.elapsed() >= APPROVAL_POLL)
            {
                approval_checked = Some(Instant::now());
                match load_approval(&setup) {
                    Ok(Some(a)) => machine.offer_approval(&a),
                    Ok(None) => {}
                    Err(code) => machine.approval_unusable(code),
                }
            }
            machine.tick(now_ms(), mono);
            thread_rt.publish(machine.status(now_ms()));
            for e in machine.take_events() {
                log::event("cloud", &[("kind", e.kind.into()), ("detail", e.detail)]);
            }
            thread::sleep(LOOP_EVERY);
        }
    });
    (Some(rt), Some(handle))
}

/// Süren ağ isteği kapanışı bekletmez: kayıtlar tek işlemde yazılır, yarıda
/// kalan adım sonraki başlangıçta yinelenir.
pub fn join_briefly(handle: JoinHandle<()>) {
    let until = Instant::now() + Duration::from_secs(2);
    while !handle.is_finished() && Instant::now() < until {
        thread::sleep(Duration::from_millis(20));
    }
    if handle.is_finished() {
        let _ = handle.join();
    } else {
        log::event("cloud_request_abandoned", &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(url: &str, extra: &str) -> Result<String, &'static str> {
        parse_config(format!(r#"{{"version":1,"server_url":"{url}"{extra}}}"#).as_bytes())
    }

    #[test]
    fn only_https_or_explicit_loopback_is_accepted() {
        assert_eq!(
            cfg("https://abc.supabase.co/", ""),
            Ok("https://abc.supabase.co".into())
        );
        let dev = r#","dev_allow_loopback_http":true"#;
        assert!(cfg("http://127.0.0.1:54321", dev).is_ok());
        for (url, extra) in [
            ("http://127.0.0.1:54321", ""),
            ("http://abc.supabase.co", dev),
            ("http://127.0.0.1:1@evil.test", dev),
            ("http://127.0.0.1.evil.test:80", dev),
            ("ftp://x", ""),
            ("https://", ""),
            ("https://user@evil.test", ""),
            ("https://abc.supabase.co/x?y", ""),
        ] {
            assert!(cfg(url, extra).is_err(), "{url}");
        }
        assert!(cfg("https://a.test", r#","service_role":"x""#).is_err());
        assert!(parse_config(br#"{"version":2,"server_url":"https://a.test"}"#).is_err());
    }

    #[test]
    fn without_configuration_nothing_runs() {
        let stop = Arc::new(AtomicBool::new(false));
        let (rt, thread) = start(CloudSetup::Disabled, None, stop);
        assert!(rt.is_none() && thread.is_none());
    }
}
