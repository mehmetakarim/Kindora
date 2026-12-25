//! Kindora Session Helper — P1.A prototipi.
//!
//! Kullanıcı oturumunda çalışır, agent'a yerel IPC ile bağlanır, periyodik
//! `PING` (kalp atışı) gönderir, yaşam döngüsü olaylarını raporlar, bağlantı
//! kaybını algılayıp yeniden bağlanır. **Kısıtlama/tam ekran arayüzü yok;
//! kendini kalıcılaştırmaz** (otomatik başlatma kaydı oluşturmaz).
//!
//! [`run_bridge`] (P1.B, ADR-0013): masaüstü uygulamasının alt süreci olarak
//! agent durumunu stdio üzerinden JSON satırlarıyla aktarır; agent'a salt
//! okunur `GET_STATUS` / `HEALTH_CHECK` / `GET_SCREEN_TIME` gönderir.
//!
//! P1.E.5B (ADR-0016 §17): köprü ayrıca salt okunur `GET_RESTRICTION` gönderir
//! ([`Client::restriction_cycle`]). Helper kısıtlama uygulamaz, kaldırmaz, süre
//! üretmez ve ekran oluşturmaz; yalnız agent'ın yanıtını aktarır.
//!
//! P1.C (ADR-0014): helper her döngüde kendi oturumundaki "son girdiden bu
//! yana geçen süre"yi [`activity::idle_ms`] ile ölçüp `REPORT_ACTIVITY` olarak
//! bildirir. Başka hiçbir kullanıcı verisi okunmaz.
//!
//! P1.D (ADR-0015): iki ayrı rol vardır.
//! - [`run_activity`] (`kindora-helper activity`): masaüstünden **bağımsız**
//!   arka plan raporlayıcısı. Oturum başına tek örnek ([`instance`]), oturum
//!   açılışında Zamanlanmış Görev ile başlar; masaüstü açılıp kapanınca durmaz.
//! - [`run_bridge`] (`kindora-helper bridge`): masaüstünün alt süreci; durum
//!   okur ve yalnız yedek raporlayıcıdır (agent arka plan helper'ını önceler).
//!
//! Raporlar anlık ölçümdür: bağlantı yokken biriktirilmez, yeniden bağlanınca
//! geçmiş için rapor gönderilmez.

pub mod activity;
#[cfg(windows)]
pub mod console_ctrl;
pub mod instance;
#[cfg(windows)]
pub mod session_end;
pub mod surface;

use ipc_protocol::bridge::{
    encode_bridge_line, AgentSnapshot, BridgeEvent, BridgeRequest, LinkState, BRIDGE_VERSION,
};
use ipc_protocol::frame::{read_frame, write_frame, FrameError};
use ipc_protocol::{
    decode_response, now_ms, ActivityReport, CommandType, ErrorCode, Payload, ReporterKind,
    Request, Response, RestrictionState, RestrictionStatus, MAX_MESSAGE_BYTES,
};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

pub trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

#[derive(Debug, Clone)]
pub struct HelperConfig {
    /// `activity` modunda rapor aralığı (eski adı: kalp atışı).
    pub heartbeat_interval: Duration,
    /// Bu süreç hangi rolle rapor gönderir (agent önceliklendirmesi için).
    pub reporter_kind: ReporterKind,
    pub response_timeout: Duration,
    pub reconnect_min: Duration,
    pub reconnect_max: Duration,
    /// Köprü modunda bağlıyken agent durumunu yenileme aralığı.
    pub bridge_poll_interval: Duration,
    /// Agent kullanım süresi için `UNAVAILABLE` dediğinde (motor henüz hazır
    /// değil) yeniden sormadan önce beklenen en kısa ve en uzun süre. Bekleme
    /// her denemede iki katına çıkar; yoğun yeniden deneme döngüsü olmaz.
    pub screen_time_retry_min: Duration,
    pub screen_time_retry_max: Duration,
    /// Köprü modunda agent yetkisiz dediğinde yeniden deneme aralığı.
    pub unauthorized_retry: Duration,
    /// Bağlantı kurulunca sunucunun beklenen Kindora Agent servisi olduğunu
    /// doğrula ([`ServerTrust`]). Yalnız kısıtlama ekranı rolleri açar;
    /// etkinlik raporlaması ve köprü bu bayrağı kullanmaz.
    pub verify_agent_server: bool,
    #[cfg(unix)]
    pub socket_path: std::path::PathBuf,
}

/// Bağlanılan sunucunun kimlik doğrulamasının sonucu (P1.E.6B.0A).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerTrust {
    /// Doğrulama istenmedi ([`HelperConfig::verify_agent_server`] kapalı).
    NotChecked,
    /// Pipe sahibi, servis kaydı ve sunucu PID'i beklenen agent'ı gösteriyor.
    Verified,
    /// Reddedildi: kısa neden kodu ve tanılama ayrıntısı (SID, PID'ler).
    Rejected { code: &'static str, detail: String },
}

impl Default for HelperConfig {
    fn default() -> Self {
        HelperConfig {
            heartbeat_interval: Duration::from_secs(5),
            reporter_kind: ReporterKind::OneShot,
            response_timeout: Duration::from_secs(3),
            reconnect_min: Duration::from_millis(250),
            reconnect_max: Duration::from_secs(5),
            bridge_poll_interval: Duration::from_secs(2),
            screen_time_retry_min: Duration::from_secs(1),
            screen_time_retry_max: Duration::from_secs(30),
            unauthorized_retry: Duration::from_secs(30),
            verify_agent_server: false,
            #[cfg(unix)]
            socket_path: ipc_protocol::transport::unix_dev::default_socket_path(),
        }
    }
}

#[derive(Debug)]
pub enum ClientError {
    Connect(io::Error),
    Unauthorized,
    ConnectionClosed,
    Timeout,
    Io(String),
    Protocol(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Connect(e) => write!(f, "connect failed: {e}"),
            ClientError::Unauthorized => write!(f, "unauthorized"),
            ClientError::ConnectionClosed => write!(f, "connection closed by agent"),
            ClientError::Timeout => write!(f, "response timeout"),
            ClientError::Io(e) => write!(f, "io: {e}"),
            ClientError::Protocol(e) => write!(f, "protocol: {e}"),
        }
    }
}

static LOG_FILE: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

/// Bu boyutu aşan kayıt dosyası açılışta `.1` olarak kenara alınır (tek kopya).
pub const MAX_LOG_BYTES: u64 = 1024 * 1024;

/// Kayıtları stderr'e ek olarak dosyaya da yazar (arka plan helper'ında stderr
/// görünmez). Süreçte bir kez çağrılır.
pub fn set_log_file(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_LOG_BYTES) {
        let mut old = path.as_os_str().to_owned();
        old.push(".1");
        let _ = std::fs::rename(path, PathBuf::from(old));
    }
    let f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    LOG_FILE
        .set(Mutex::new(f))
        .map_err(|_| io::Error::other("log file already set"))
}

/// Windows: `%LOCALAPPDATA%\Kindora\helper\activity.log` (kullanıcının kendi
/// profili; tuş, ekran veya içerik içermez). Diğer: yok.
pub fn default_activity_log() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(|d| {
            PathBuf::from(d)
                .join("Kindora")
                .join("helper")
                .join("activity.log")
        })
    } else {
        None
    }
}

pub fn log_event(name: &str, fields: &[(&str, String)]) {
    let mut line = format!("ts_ms={} event={}", now_ms(), name);
    for (k, v) in fields {
        if v.contains(char::is_whitespace) || v.is_empty() {
            line.push_str(&format!(" {k}={v:?}"));
        } else {
            line.push_str(&format!(" {k}={v}"));
        }
    }
    eprintln!("{line}");
    if let Some(f) = LOG_FILE.get() {
        if let Ok(mut f) = f.lock() {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// Önceki çalıştırmanın temiz bitip bitmediğini izleyen dosya
/// (`<kayıt>.running`). Süreç sonlandırılır veya çökerse dosya kalır; bir
/// sonraki açılış bunu `previous_exit=unclean` olarak kaydeder.
pub struct RunMarker(PathBuf);

impl RunMarker {
    /// Dönüş: (iz, önceki çalıştırma temiz bitmediyse onun içeriği).
    pub fn create(log_file: &Path) -> (Option<RunMarker>, Option<String>) {
        let mut p = log_file.as_os_str().to_owned();
        p.push(".running");
        let path = PathBuf::from(p);
        let previous = std::fs::read_to_string(&path)
            .ok()
            .map(|s| s.trim().chars().take(80).collect());
        let content = format!("pid={} started_ms={}", std::process::id(), now_ms());
        let marker = std::fs::write(&path, content).ok().map(|_| RunMarker(path));
        (marker, previous)
    }

    /// Temiz çıkış: iz silinir.
    pub fn clear(self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn connect_stream(cfg: &HelperConfig) -> io::Result<(Box<dyn Stream>, Option<u32>, ServerTrust)> {
    #[cfg(unix)]
    {
        let s = ipc_protocol::transport::unix_dev::connect(&cfg.socket_path, cfg.response_timeout)?;
        // Geliştirme taşımasında sunucu kimliği doğrulanamaz: istenirse reddedilir.
        let trust = if cfg.verify_agent_server {
            ServerTrust::Rejected {
                code: ipc_protocol::transport::server_identity::Rejection::UnsupportedPlatform
                    .as_code(),
                detail: String::new(),
            }
        } else {
            ServerTrust::NotChecked
        };
        Ok((Box::new(s), None, trust))
    }
    #[cfg(windows)]
    {
        let s = ipc_protocol::transport::windows_pipe::connect(
            cfg.response_timeout,
            cfg.response_timeout,
        )?;
        let server_pid = s.server_process_id();
        let trust = if cfg.verify_agent_server {
            verify_server(&s)
        } else {
            ServerTrust::NotChecked
        };
        Ok((Box::new(s), server_pid, trust))
    }
}

/// Bağlı pipe'ın sunucusunu doğrular: pipe sahibi `LocalService`, Kindora
/// servisi SCM'de çalışıyor ve bu klasördeki agent dosyasıyla kayıtlı, sunucu
/// PID'i servis PID'i. Ayrıntı: `ipc_protocol::transport::server_identity`.
#[cfg(windows)]
fn verify_server(stream: &ipc_protocol::transport::windows_pipe::PipeStream) -> ServerTrust {
    use ipc_protocol::transport::server_identity::{judge, AGENT_EXE_NAME, AGENT_SERVICE_NAME};
    let facts =
        ipc_protocol::transport::windows_pipe::collect_server_facts(stream, AGENT_SERVICE_NAME);
    let expected = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(AGENT_EXE_NAME)))
        .unwrap_or_default();
    match judge(&facts, &expected) {
        Ok(()) => ServerTrust::Verified,
        Err(r) => {
            let opt = |v: Option<u32>| v.map_or_else(|| "-".into(), |v| v.to_string());
            let (service_pid, service_err) = match &facts.service {
                Ok(s) => (
                    if s.running {
                        s.pid.to_string()
                    } else {
                        "stopped".into()
                    },
                    "-".to_string(),
                ),
                Err(e) => ("-".into(), e.clone()),
            };
            ServerTrust::Rejected {
                code: r.as_code(),
                detail: format!(
                    "owner={} server_pid={} service_pid={} service_error={}",
                    facts
                        .pipe_owner_sid
                        .clone()
                        .unwrap_or_else(|e| format!("error:{e}")),
                    opt(facts.server_pid),
                    service_pid,
                    service_err
                ),
            }
        }
    }
}

/// Geçici "hazır değil" yanıtından sonra yeniden denemeyi geciktirir.
#[derive(Debug, Clone, Copy, Default)]
struct RetryGate {
    not_before: Option<Instant>,
    delay: Duration,
}

impl RetryGate {
    fn open(&self, now: Instant) -> bool {
        self.not_before.is_none_or(|t| now >= t)
    }

    fn defer(&mut self, now: Instant, min: Duration, max: Duration) {
        self.delay = if self.delay.is_zero() {
            min
        } else {
            (self.delay * 2).min(max)
        };
        self.not_before = Some(now + self.delay);
    }

    fn reset(&mut self) {
        *self = RetryGate::default();
    }
}

/// Agent'ın bir kullanım süresi isteğine verdiği yanıtın anlamı (BUG-012).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Reply<T> {
    Ready(T),
    /// `UNAVAILABLE`: motor henüz hazır değil veya çalışmıyor — **geçici**.
    NotReady,
    /// `UNKNOWN_COMMAND`: eski agent protokolü — bu bağlantıda kalıcı.
    Unsupported,
}

/// Yanıtı sınıflandırır. Beklenmeyen hata kodu veya yük sessizce "desteklenmiyor"
/// sayılmaz; protokol hatası olarak yukarı taşınır.
fn classify<T>(
    command: CommandType,
    resp: Response,
    extract: impl FnOnce(Payload) -> Option<T>,
) -> Result<Reply<T>, ClientError> {
    match resp.error_code {
        Some(ErrorCode::Unavailable) => Ok(Reply::NotReady),
        Some(ErrorCode::UnknownCommand) => Ok(Reply::Unsupported),
        Some(code) => Err(ClientError::Protocol(format!(
            "unexpected error {code:?} for {}",
            command.as_str()
        ))),
        None => resp
            .payload
            .and_then(extract)
            .map(Reply::Ready)
            .ok_or_else(|| {
                ClientError::Protocol(format!("unexpected payload for {}", command.as_str()))
            }),
    }
}

/// Bir etkinlik raporu döngüsünün sonucu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportOutcome {
    /// Agent raporu aldı; `true`: kabul edilen raporlayıcı bu bağlantı.
    Acked(bool),
    /// Motor hazır değil; rapor sonra yeniden denenecek (geçici).
    NotReady,
    /// Yeniden deneme bekleniyor; bu döngüde istek gönderilmedi.
    Deferred,
    /// Agent bu komutu tanımıyor (eski sürüm); bir daha gönderilmez.
    Unsupported,
}

pub struct Client {
    stream: Box<dyn Stream>,
    id_prefix: String,
    counter: u64,
    /// Windows: pipe sunucusunun PID'i (kayıt için).
    pub server_pid: Option<u32>,
    /// Sunucu kimliği doğrulamasının sonucu (yalnız istenirse yapılır).
    pub server_trust: ServerTrust,
    /// Agent kullanım süresi komutlarını **tanımıyorsa** (`UNKNOWN_COMMAND`,
    /// eski sürüm) bu bağlantıda bir daha gönderilmez; hata bütçesi tüketilmez.
    /// `UNAVAILABLE` bu bayrağı kapatmaz (BUG-012).
    screen_time_supported: bool,
    report_gate: RetryGate,
    status_gate: RetryGate,
    /// `GET_RESTRICTION` için ayrı bayrak: yalnız `UNKNOWN_COMMAND` kapatır ve
    /// yalnız bu bağlantı için. Kullanım süresi desteğinden bağımsızdır.
    restriction_supported: bool,
    restriction_gate: RetryGate,
    retry_min: Duration,
    retry_max: Duration,
    reporter_kind: ReporterKind,
}

impl Client {
    pub fn connect(cfg: &HelperConfig) -> Result<Self, ClientError> {
        let (stream, server_pid, server_trust) =
            connect_stream(cfg).map_err(ClientError::Connect)?;
        Ok(Client {
            stream,
            id_prefix: format!("h{}-{}", std::process::id(), now_ms()),
            counter: 0,
            server_pid,
            server_trust,
            screen_time_supported: true,
            report_gate: RetryGate::default(),
            status_gate: RetryGate::default(),
            restriction_supported: true,
            restriction_gate: RetryGate::default(),
            retry_min: cfg.screen_time_retry_min,
            retry_max: cfg.screen_time_retry_max,
            reporter_kind: cfg.reporter_kind,
        })
    }

    /// Hazır bir akış üzerinde istemci kurar (testler: sahte agent).
    #[doc(hidden)]
    pub fn from_stream(stream: Box<dyn Stream>, cfg: &HelperConfig) -> Self {
        Client {
            stream,
            id_prefix: format!("t{}", now_ms()),
            counter: 0,
            server_pid: None,
            server_trust: ServerTrust::NotChecked,
            screen_time_supported: true,
            report_gate: RetryGate::default(),
            status_gate: RetryGate::default(),
            restriction_supported: true,
            restriction_gate: RetryGate::default(),
            retry_min: cfg.screen_time_retry_min,
            retry_max: cfg.screen_time_retry_max,
            reporter_kind: cfg.reporter_kind,
        }
    }

    pub fn request(&mut self, command: CommandType) -> Result<Response, ClientError> {
        self.counter += 1;
        let id = format!("{}-{}", self.id_prefix, self.counter);
        self.send(Request::new(id, command))
    }

    /// Bir kural taslağını agent'a **önizleme** için gönderir (P2.A). Salt
    /// okunur: agent taslağı doğrular ve değerlendirir, hiçbir şeyi kaydetmez.
    pub fn preview_policy(
        &mut self,
        draft: ipc_protocol::PolicyRules,
    ) -> Result<Response, ClientError> {
        self.counter += 1;
        let id = format!("{}-{}", self.id_prefix, self.counter);
        self.send(Request::preview_policy(id, draft))
    }

    /// Bu oturumun etkinlik sinyalini bildirir (yalnız son girdiden bu yana geçen süre).
    pub fn report_activity(&mut self, idle_ms: Option<u64>) -> Result<Response, ClientError> {
        self.counter += 1;
        let id = format!("{}-{}", self.id_prefix, self.counter);
        self.send(Request::report_activity(
            id,
            ActivityReport {
                idle_ms,
                kind: Some(self.reporter_kind),
            },
        ))
    }

    pub fn screen_time_supported(&self) -> bool {
        self.screen_time_supported
    }

    pub fn restriction_supported(&self) -> bool {
        self.restriction_supported
    }

    /// Agent'ın kısıtlama durumunu **okur** (P1.E.5B). Her zaman bir durum
    /// döner; yalnız bağlantı/çerçeve düzeyindeki hatalar `Err` olur.
    ///
    /// - Agent'ın tutarlı yanıtı aynen aktarılır (`DISABLED`, `FREE`,
    ///   `RESTRICTED`, agent hazır değilse `UNAVAILABLE`). Helper kalan süreyi
    ///   kendisi üretmez veya ileri saymaz; önceki yanıtı da saklamaz.
    /// - `UNKNOWN_COMMAND` (eski agent): `UNSUPPORTED`; bu bağlantıda bir daha
    ///   sorulmaz. Yeni bağlantı yeniden sorar.
    /// - `UNAVAILABLE` hata kodu, beklenmeyen hata, beklenmeyen/çözülemeyen
    ///   yük veya tutarsız yanıt: `UNAVAILABLE` (`detail`: neden). Bağlantı
    ///   korunur; yeniden sorgu artan beklemeyle sınırlanır. Bu durumlar
    ///   hiçbir zaman `FREE` veya `UNSUPPORTED` olarak gösterilmez.
    pub fn restriction_cycle(&mut self) -> Result<RestrictionStatus, ClientError> {
        let local = |state, detail| RestrictionStatus::inactive(state, detail, now_ms());
        if !self.restriction_supported {
            return Ok(local(RestrictionState::Unsupported, None));
        }
        let now = Instant::now();
        if !self.restriction_gate.open(now) {
            return Ok(local(RestrictionState::Unavailable, Some("retry_pending")));
        }
        self.counter += 1;
        let id = format!("{}-{}", self.id_prefix, self.counter);
        let body = self.exchange(&Request::new(id.clone(), CommandType::GetRestriction))?;
        let problem = match read_restriction(&id, &body)? {
            RestrictionReply::Status(status) => {
                self.restriction_gate.reset();
                return Ok(status);
            }
            RestrictionReply::Unsupported => {
                self.restriction_supported = false;
                return Ok(local(RestrictionState::Unsupported, None));
            }
            RestrictionReply::Problem(code) => code,
        };
        self.restriction_gate
            .defer(now, self.retry_min, self.retry_max);
        Ok(local(RestrictionState::Unavailable, Some(problem)))
    }

    /// Bu oturumun etkinliğini bildirir ve yanıtı sınıflandırır.
    ///
    /// `UNAVAILABLE` geçicidir: sonraki döngülerde (artan bekleme ile) yeniden
    /// denenir. Yalnız `UNKNOWN_COMMAND` kalıcıdır. Beklenmeyen yanıt hatadır.
    pub fn report_cycle(&mut self) -> Result<ReportOutcome, ClientError> {
        if !self.screen_time_supported {
            return Ok(ReportOutcome::Unsupported);
        }
        let now = Instant::now();
        if !self.report_gate.open(now) {
            return Ok(ReportOutcome::Deferred);
        }
        let resp = self.report_activity(activity::idle_ms())?;
        match classify(CommandType::ReportActivity, resp, |p| match p {
            Payload::ActivityAck { applied } => Some(applied),
            _ => None,
        })? {
            Reply::Ready(applied) => {
                self.report_gate.reset();
                Ok(ReportOutcome::Acked(applied))
            }
            Reply::NotReady => {
                self.report_gate.defer(now, self.retry_min, self.retry_max);
                Ok(ReportOutcome::NotReady)
            }
            Reply::Unsupported => {
                self.screen_time_supported = false;
                Ok(ReportOutcome::Unsupported)
            }
        }
    }

    /// Etkinlik raporu + kullanım süresi durumu.
    ///
    /// `Ok(None)`: bu döngüde durum yok — agent eski sürüm (kalıcı), motor
    /// henüz hazır değil (geçici; sonraki döngülerde yeniden sorulur) veya
    /// yeniden deneme bekleniyor.
    pub fn screen_time_cycle(
        &mut self,
    ) -> Result<Option<Box<ipc_protocol::ScreenTimeStatus>>, ClientError> {
        match self.report_cycle()? {
            ReportOutcome::Acked(_) => {}
            // Motor yoksa durum da yoktur; köprü için rapor zorunlu değildir.
            ReportOutcome::NotReady | ReportOutcome::Deferred | ReportOutcome::Unsupported => {
                return Ok(None)
            }
        }
        let now = Instant::now();
        if !self.status_gate.open(now) {
            return Ok(None);
        }
        let resp = self.request(CommandType::GetScreenTime)?;
        match classify(CommandType::GetScreenTime, resp, |p| match p {
            Payload::ScreenTime(s) => Some(s),
            _ => None,
        })? {
            Reply::Ready(status) => {
                self.status_gate.reset();
                Ok(Some(status))
            }
            Reply::NotReady => {
                self.status_gate.defer(now, self.retry_min, self.retry_max);
                Ok(None)
            }
            Reply::Unsupported => {
                self.screen_time_supported = false;
                Ok(None)
            }
        }
    }

    fn send(&mut self, req: Request) -> Result<Response, ClientError> {
        let id = req.message_id.clone();
        let resp_body = self.exchange(&req)?;
        let resp = decode_response(&resp_body).map_err(|e| ClientError::Protocol(e.to_string()))?;
        if resp.error_code == Some(ErrorCode::Unauthorized) {
            return Err(ClientError::Unauthorized);
        }
        if resp.message_id.as_deref() != Some(id.as_str()) {
            return Err(ClientError::Protocol("response message_id mismatch".into()));
        }
        Ok(resp)
    }

    /// Bir istek çerçevesi yazar ve yanıt çerçevesinin gövdesini okur.
    fn exchange(&mut self, req: &Request) -> Result<Vec<u8>, ClientError> {
        let body = serde_json::to_vec(req).map_err(|e| ClientError::Protocol(e.to_string()))?;
        if let Err(write_err) = write_frame(&mut self.stream, &body) {
            // Agent yetkisiz istemciye UNAUTHORIZED yazıp bağlantıyı kapatmış
            // olabilir; yazma hatasından önce tamponda bekleyen yanıtı oku.
            if let Ok(b) = read_frame(&mut self.stream, MAX_MESSAGE_BYTES) {
                if let Ok(r) = decode_response(&b) {
                    if r.error_code == Some(ErrorCode::Unauthorized) {
                        return Err(ClientError::Unauthorized);
                    }
                }
            }
            return Err(map_frame_error(write_err));
        }
        read_frame(&mut self.stream, MAX_MESSAGE_BYTES).map_err(map_frame_error)
    }
}

/// `GET_RESTRICTION` yanıtının anlamı.
enum RestrictionReply {
    Status(RestrictionStatus),
    /// `UNKNOWN_COMMAND`: eski agent.
    Unsupported,
    /// Yanıt bu isteğe ait ama kullanılamıyor (neden kodu).
    Problem(&'static str),
}

/// Yanıt gövdesini iki aşamada okur: önce zarf (bu isteğe mi ait?), sonra yük.
/// Zarf bu isteğe ait değilse akışın eşlemesi güvenilmezdir: protokol hatası
/// (bağlantı yenilenir). Zarf doğru ama yük bozuk/bilinmeyen/tutarsızsa
/// bağlantı korunur ve neden kodu döner.
fn read_restriction(id: &str, body: &[u8]) -> Result<RestrictionReply, ClientError> {
    let value: serde_json::Value = serde_json::from_slice(body)
        .map_err(|e| ClientError::Protocol(format!("GET_RESTRICTION: {e}")))?;
    let field = |name: &str| value.get(name).and_then(serde_json::Value::as_str);
    let error = field("error_code");
    if error == Some("UNAUTHORIZED") {
        return Err(ClientError::Unauthorized);
    }
    if field("message_id") != Some(id) {
        return Err(ClientError::Protocol(
            "response message_id mismatch for GET_RESTRICTION".into(),
        ));
    }
    Ok(match (error, value.get("payload")) {
        (Some("UNKNOWN_COMMAND"), _) => RestrictionReply::Unsupported,
        (Some("UNAVAILABLE"), _) => RestrictionReply::Problem("agent_unavailable"),
        (Some(_), _) => RestrictionReply::Problem("unexpected_error"),
        (None, None) => RestrictionReply::Problem("missing_payload"),
        (None, Some(payload)) => match serde_json::from_value::<Payload>(payload.clone()) {
            Ok(Payload::Restriction(status)) => match status.validate() {
                Ok(()) => RestrictionReply::Status(status),
                Err(code) => RestrictionReply::Problem(code),
            },
            Ok(_) => RestrictionReply::Problem("unexpected_payload"),
            Err(_) => RestrictionReply::Problem("invalid_response"),
        },
    })
}

fn map_frame_error(e: FrameError) -> ClientError {
    match e {
        FrameError::Closed => ClientError::ConnectionClosed,
        FrameError::Idle => ClientError::Timeout,
        FrameError::Io(e) if e.kind() == io::ErrorKind::BrokenPipe => ClientError::ConnectionClosed,
        other => ClientError::Io(other.to_string()),
    }
}

/// `shutdown` ayarlanana kadar `d` süresi bekler. `true`: kapanma istendi.
fn sleep_or_shutdown(d: Duration, shutdown: &AtomicBool) -> bool {
    let end = Instant::now() + d;
    while Instant::now() < end {
        if shutdown.load(Ordering::SeqCst) {
            return true;
        }
        thread::sleep(Duration::from_millis(25).min(end - Instant::now()));
    }
    shutdown.load(Ordering::SeqCst)
}

/// Arka plan helper'ında yeniden bağlanma aralığının üst sınırı (agent
/// kapalıyken düşük kaynak kullanımı).
pub const ACTIVITY_RECONNECT_MAX: Duration = Duration::from_secs(10);

/// Bağımsız arka plan raporlayıcısı (`activity`; eski adı `run`).
///
/// Bağlan → `GET_STATUS` → her aralıkta yalnız `REPORT_ACTIVITY` → kopunca
/// üstel geri çekilmeyle (en çok [`ACTIVITY_RECONNECT_MAX`]) yeniden bağlan.
/// Agent yetkisiz derse `unauthorized_retry` kadar bekler. Kayıt yalnız durum
/// geçişlerinde yazılır. Agent kullanım süresini desteklemiyorsa `PING` gönderir.
pub fn run_activity(cfg: &HelperConfig, shutdown: &AtomicBool) {
    log_event(
        "helper_started",
        &[
            ("pid", std::process::id().to_string()),
            ("kind", cfg.reporter_kind.as_str().into()),
            ("version", env!("CARGO_PKG_VERSION").into()),
            (
                "interval_ms",
                cfg.heartbeat_interval.as_millis().to_string(),
            ),
        ],
    );
    let reconnect_max = cfg.reconnect_max.max(ACTIVITY_RECONNECT_MAX);
    let mut backoff = cfg.reconnect_min;
    let mut connects: u64 = 0;
    let mut failing = false;

    'outer: while !shutdown.load(Ordering::SeqCst) {
        let mut client = match Client::connect(cfg) {
            Ok(c) => c,
            Err(e) => {
                // Agent kapalıyken her denemede satır yazılmaz.
                if !failing {
                    failing = true;
                    log_event(
                        "connect_failed",
                        &[
                            ("error", e.to_string()),
                            ("retry_ms", backoff.as_millis().to_string()),
                        ],
                    );
                }
                if sleep_or_shutdown(backoff, shutdown) {
                    break;
                }
                backoff = (backoff * 2).min(reconnect_max);
                continue;
            }
        };
        failing = false;
        backoff = cfg.reconnect_min;
        connects += 1;
        let connected_at = Instant::now();
        let mut fields = vec![("reconnects", (connects - 1).to_string())];
        if let Some(pid) = client.server_pid {
            fields.push(("server_pid", pid.to_string()));
        }
        log_event("connected", &fields);

        let lost = |e: &ClientError, phase: &str, last_ok: Instant| {
            log_event(
                "connection_lost",
                &[
                    ("reason", e.to_string()),
                    ("phase", phase.into()),
                    (
                        "since_last_ok_ms",
                        last_ok.elapsed().as_millis().to_string(),
                    ),
                    (
                        "connected_ms",
                        connected_at.elapsed().as_millis().to_string(),
                    ),
                ],
            );
        };
        match client.request(CommandType::GetStatus) {
            Ok(r) => log_event(
                "agent_status",
                &[(
                    "payload",
                    serde_json::to_string(&r.payload).unwrap_or_default(),
                )],
            ),
            Err(e) => {
                lost(&e, "status", connected_at);
                if matches!(e, ClientError::Unauthorized)
                    && sleep_or_shutdown(cfg.unauthorized_retry, shutdown)
                {
                    break 'outer;
                }
                continue 'outer;
            }
        }

        let mut last_ok = Instant::now();
        let mut accepted: Option<bool> = None;
        let mut first = true;
        loop {
            // İlk rapor bağlanır bağlanmaz; sonrakiler aralıkla.
            if !first && sleep_or_shutdown(cfg.heartbeat_interval, shutdown) {
                break 'outer;
            }
            first = false;
            // Rapor kabul edildiyse kalp atışı odur; aksi halde (eski agent,
            // motor hazır değil, yeniden deneme bekleniyor) bağlantı PING ile
            // canlı tutulur ve rapor sonraki döngülerde yeniden denenir.
            let beat = match client.report_cycle() {
                Ok(ReportOutcome::Acked(applied)) => Ok(Some(applied)),
                Ok(_) => client.request(CommandType::Ping).map(|_| None),
                Err(e) => Err(e),
            };
            match beat {
                Ok(applied) => {
                    last_ok = Instant::now();
                    if applied.is_some() && applied != accepted {
                        // Tek raporlayıcı kuralı: başka raporlayıcı varsa beklemede.
                        log_event(
                            if applied == Some(true) {
                                "reporter_active"
                            } else {
                                "reporter_standby"
                            },
                            &[],
                        );
                        accepted = applied;
                    }
                }
                Err(e) => {
                    lost(&e, "report", last_ok);
                    if matches!(e, ClientError::Unauthorized)
                        && sleep_or_shutdown(cfg.unauthorized_retry, shutdown)
                    {
                        break 'outer;
                    }
                    continue 'outer;
                }
            }
        }
    }
    log_event("helper_stopped", &[]);
}

/// Köprü bekleme sonucu.
enum Wake {
    Timeout,
    Refresh,
    Shutdown,
}

/// Masaüstünden gelen `refresh` istekleri en sık bu aralıkla uygulanır.
const MIN_REFRESH_GAP: Duration = Duration::from_millis(500);

/// `d` kadar bekler; masaüstünden `refresh` gelirse (en erken
/// [`MIN_REFRESH_GAP`] sonra) veya kapanma istenirse erken döner.
fn wait_bridge(d: Duration, requests: &Receiver<BridgeRequest>, shutdown: &AtomicBool) -> Wake {
    let start = Instant::now();
    let end = start + d;
    let mut refresh = false;
    loop {
        if shutdown.load(Ordering::SeqCst) {
            return Wake::Shutdown;
        }
        let now = Instant::now();
        if refresh && now >= start + MIN_REFRESH_GAP {
            return Wake::Refresh;
        }
        let left = end.saturating_duration_since(now);
        if left.is_zero() {
            return Wake::Timeout;
        }
        match requests.recv_timeout(left.min(Duration::from_millis(100))) {
            Ok(BridgeRequest::Refresh) => refresh = true,
            Err(RecvTimeoutError::Timeout) => {}
            // stdin kapandı: masaüstü gitti.
            Err(RecvTimeoutError::Disconnected) => {
                shutdown.store(true, Ordering::SeqCst);
                return Wake::Shutdown;
            }
        }
    }
}

/// `REPORT_ACTIVITY` + `GET_SCREEN_TIME` + `GET_STATUS` + `HEALTH_CHECK` +
/// `GET_RESTRICTION` → tek anlık görüntü. Kullanım süresi alınamazsa (eski
/// agent, motor yok) `screen_time: None` olur; masaüstü bunu ölçüm yok olarak
/// gösterir. Kısıtlama durumu her döngüde agent'tan yeniden okunur; önceki
/// döngünün `RESTRICTED` yanıtı yeniden kullanılmaz.
pub fn poll_snapshot(client: &mut Client) -> Result<AgentSnapshot, ClientError> {
    let started = Instant::now();
    let screen_time = client.screen_time_cycle()?;
    let status = client.request(CommandType::GetStatus)?;
    let health = client.request(CommandType::HealthCheck)?;
    let restriction = client.restriction_cycle()?;
    match (status.payload, health.payload) {
        (
            Some(Payload::Status {
                agent_version,
                run_mode,
                uptime_secs,
                connected_clients,
            }),
            Some(Payload::Health { healthy, checks }),
        ) => Ok(AgentSnapshot {
            agent_version,
            run_mode,
            uptime_secs,
            connected_clients,
            healthy,
            checks,
            received_at_ms: now_ms(),
            round_trip_ms: started.elapsed().as_millis() as u64,
            screen_time,
            restriction: Some(restriction),
        }),
        _ => Err(ClientError::Protocol("unexpected payload".into())),
    }
}

/// Köprü ana döngüsü. `emit` false dönerse (çıkış borusu kapandı) döngü biter.
///
/// - Bağlantı denemeleri üstel geri çekilmeli (`reconnect_min` → `reconnect_max`);
///   yetkisiz yanıtta `unauthorized_retry`. Yoğun döngü yok.
/// - Kayıt (stderr) yalnız durum geçişlerinde yazılır; satır sayısı sınırlıdır.
pub fn run_bridge(
    cfg: &HelperConfig,
    requests: &Receiver<BridgeRequest>,
    shutdown: &AtomicBool,
    emit: &mut dyn FnMut(&BridgeEvent) -> bool,
) {
    let mut send = |e: BridgeEvent| {
        if !emit(&e) {
            shutdown.store(true, Ordering::SeqCst);
        }
    };
    send(BridgeEvent::Hello {
        bridge_version: BRIDGE_VERSION,
        helper_version: env!("CARGO_PKG_VERSION").into(),
        pid: std::process::id(),
    });
    log_event("bridge_started", &[("pid", std::process::id().to_string())]);
    send(BridgeEvent::Link {
        state: LinkState::Connecting,
        attempt: 0,
        retry_in_ms: None,
        reason: None,
    });

    let mut backoff = cfg.reconnect_min;
    let mut attempt: u32 = 0;
    let mut last_logged: Option<LinkState> = None;
    let mut log_transition = |state: LinkState, reason: &str| {
        if last_logged != Some(state) {
            log_event(
                "bridge_link",
                &[
                    ("state", format!("{state:?}")),
                    ("reason", reason.to_string()),
                ],
            );
            last_logged = Some(state);
        }
    };

    // Kısıtlama durumu yalnız değiştiğinde kaydedilir (yalnız durum ve kod).
    let mut last_restriction: Option<(RestrictionState, Option<String>)> = None;

    'outer: while !shutdown.load(Ordering::SeqCst) {
        let failure = match Client::connect(cfg) {
            Err(e) => e,
            Ok(mut client) => {
                let mut connected = false;
                loop {
                    match poll_snapshot(&mut client) {
                        Ok(snap) => {
                            let seen = snap
                                .restriction
                                .as_ref()
                                .map(|r| (r.state, r.detail.clone()));
                            if seen != last_restriction {
                                if let Some((state, detail)) = &seen {
                                    log_event(
                                        "bridge_restriction",
                                        &[
                                            ("state", state.as_str().into()),
                                            (
                                                "detail",
                                                detail.clone().unwrap_or_else(|| "-".into()),
                                            ),
                                        ],
                                    );
                                }
                                last_restriction = seen;
                            }
                            if !connected {
                                connected = true;
                                attempt = 0;
                                backoff = cfg.reconnect_min;
                                log_transition(LinkState::Connected, "");
                                send(BridgeEvent::Link {
                                    state: LinkState::Connected,
                                    attempt: 0,
                                    retry_in_ms: None,
                                    reason: None,
                                });
                            }
                            send(BridgeEvent::Snapshot(snap));
                        }
                        Err(e) => break e,
                    }
                    if let Wake::Shutdown =
                        wait_bridge(cfg.bridge_poll_interval, requests, shutdown)
                    {
                        break 'outer;
                    }
                }
            }
        };

        attempt = attempt.saturating_add(1);
        let (state, retry) = if matches!(failure, ClientError::Unauthorized) {
            (LinkState::Unauthorized, cfg.unauthorized_retry)
        } else {
            (LinkState::Disconnected, backoff)
        };
        let reason = failure.to_string();
        log_transition(state, &reason);
        send(BridgeEvent::Link {
            state,
            attempt,
            retry_in_ms: Some(retry.as_millis() as u64),
            reason: Some(reason),
        });
        if state == LinkState::Disconnected {
            backoff = (backoff * 2).min(cfg.reconnect_max);
        }
        match wait_bridge(retry, requests, shutdown) {
            Wake::Shutdown => break,
            Wake::Timeout | Wake::Refresh => {}
        }
        send(BridgeEvent::Link {
            state: LinkState::Connecting,
            attempt,
            retry_in_ms: None,
            reason: None,
        });
    }
    log_event("bridge_stopped", &[]);
}

/// Satır biçiminde bir köprü olayı yazar.
pub fn write_bridge_event(out: &mut dyn Write, event: &BridgeEvent) -> bool {
    let mut line = encode_bridge_line(event);
    line.push('\n');
    out.write_all(line.as_bytes())
        .and_then(|_| out.flush())
        .is_ok()
}
