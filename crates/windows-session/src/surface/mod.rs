//! `RestrictionSurface` — kısıtlama ekranının yaşam döngüsü (P1.E.6A,
//! ADR-0016 §18).
//!
//! **Bu aşama yalnız yaşam döngüsünü kanıtlar.** Pencere normal boyutlu bir
//! tanılama penceresidir: tam ekran değildir, en üstte durmaz, odak almaz,
//! girdi engellemez, kanca kurmaz, program sonlandırmaz ve kullanıcı
//! tarafından kapatılabilir. Yalnız açık DEV/CI bayrağıyla
//! (`kindora-helper activity --dev-restriction-surface`) çalışır.
//!
//! P1.E.6B.0'dan beri (ADR-0016 §19) bu bileşen `activity` sürecinde değil,
//! onun başlattığı ayrı `kindora-helper surface` sürecinde çalışır
//! (`process`); `activity` yalnız gözetir (`supervisor`) ve pencere
//! oluşturmaz. Buradaki karar mantığı ve süreç içi watchdog değişmedi.
//!
//! Sorumluluk ayrımı:
//!
//! - Yetkili durum **agent'tadır**. Bu bileşen yalnız salt okunur
//!   `GET_RESTRICTION` yanıtını gözler; pencerenin açılması, kapanması veya
//!   kullanıcının kapatması agent'ın durumunu **değiştirmez** (IPC'de bunu
//!   yapabilecek komut da yoktur).
//! - Görünürlük kararı yalnız **doğrulanmış, taze** bir `RESTRICTED` anlık
//!   görüntüsüne ("kanıt") dayanır. Kanıt yoksa veya eskidiyse pencere kalkar
//!   (fail-open): agent yok, bağlantı koptu, `UNAVAILABLE`, `UNSUPPORTED`,
//!   bozuk/tutarsız yanıt, bayat anlık görüntü, dönem değişikliği.
//!
//! Üç iş parçacığı (bkz. `win32`):
//!
//! 1. **Sorgu**: saniyede bir agent'a sorar (IPC hiçbir zaman UI iş
//!    parçacığında yapılmaz) ve [`Controller::observe`] çağırır.
//! 2. **UI**: Win32 ileti döngüsü; kısa aralıklı zamanlayıcıyla
//!    [`Controller::desired`] kararını uygular. Kanıtın yaşını kendisi de
//!    denetler: sorgu iş parçacığı takılırsa pencere yine kalkar.
//! 3. **Watchdog**: kilit kullanmaz (yalnız atomikler ve işletim sisteminin
//!    pencere durumu). UI iş parçacığı takılırsa pencereyi önce iletiyle
//!    kapatmayı dener, olmazsa **süreci sonlandırır** — pencereyi kaldırmanın
//!    UI iş parçacığına bağlı olmayan tek kesin yolu budur.
//!
//! Bu dosyadaki mantık platformdan bağımsızdır ve saat dışarıdan verilir.

pub mod layout;
#[cfg(windows)]
pub mod process;
pub mod supervisor;
#[cfg(windows)]
pub mod win32;

use crate::{Client, ClientError, HelperConfig};
use ipc_protocol::{CommandType, RestrictionState, RestrictionStatus};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Agent'a sorgu aralığı.
pub const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// UI iş parçacığının kararı uygulama aralığı.
pub const UI_TICK: Duration = Duration::from_millis(200);
/// Son doğrulanmış `RESTRICTED` anlık görüntüsü bu süreden eskiyse pencere
/// gösterilmez. Sorgu aralığının birkaç katıdır: tek bir geciken yanıt
/// pencereyi titretmez, kopuk bağlantı ise hızla fark edilir.
pub const MAX_PROOF_AGE: Duration = Duration::from_secs(4);
/// Anlık görüntünün `computed_at_ms` değeri ile helper'ın duvar saati
/// arasındaki en büyük kabul edilen fark (aynı makine).
pub const MAX_SNAPSHOT_SKEW_MS: u64 = 5_000;
/// Watchdog: kanıt bu kadar süredir yokken pencere hâlâ görünürse kapatma
/// iletisi gönderilir (UI iş parçacığı çalışıyorsa zaten kapatmış olmalıydı).
pub const WATCHDOG_FORCE_HIDE_AFTER: Duration = Duration::from_millis(5_500);
/// Watchdog: pencere bu süreden sonra hâlâ görünürse süreç sonlandırılır.
pub const WATCHDOG_TERMINATE_AFTER: Duration = Duration::from_secs(7);
/// Watchdog denetim aralığı.
pub const WATCHDOG_TICK: Duration = Duration::from_millis(250);
/// Güvenilir durum kaybından sonra pencerenin en geç görünmez olması gereken
/// süre (kabul sınırı; testler bununla ölçer).
pub const INVISIBLE_DEADLINE: Duration = Duration::from_secs(10);
/// Watchdog'un süreci sonlandırırken kullandığı çıkış kodu.
pub const WATCHDOG_EXIT_CODE: u32 = 86;

/// Ekranın durumu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceState {
    /// Pencere yok; agent güvenilir biçimde "kısıtlama yok" dedi (`FREE`,
    /// `DISABLED`) veya kullanıcı bu kısıtlamanın penceresini kapattı.
    Hidden,
    /// Pencere görünür; taze `RESTRICTED` kanıtı var.
    Visible,
    /// Pencere hâlâ görünür ama artık gösterilmemeli; kapanması bekleniyor.
    Closing,
    /// Pencere yok ve güvenilir durum da yok (fail-open).
    Unavailable,
}

impl SurfaceState {
    pub fn as_str(self) -> &'static str {
        match self {
            SurfaceState::Hidden => "HIDDEN",
            SurfaceState::Visible => "VISIBLE",
            SurfaceState::Closing => "CLOSING",
            SurfaceState::Unavailable => "UNAVAILABLE",
        }
    }
}

/// Sorgu iş parçacığının bir döngüde gördüğü.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observation {
    /// Agent'tan (veya helper'ın yanıt sınıflandırmasından) gelen durum.
    Status {
        status: RestrictionStatus,
        /// İsteğin gidiş-dönüş süresi.
        rtt: Duration,
    },
    /// Bağlantı yok / koptu / yetkisiz.
    Disconnected(String),
}

/// Durumun kaynağı. Üretimde [`AgentSource`]; testlerde betikli kaynak.
pub trait StatusSource: Send {
    fn poll(&mut self) -> Observation;
}

/// Pencereyi göstermeye yetkili, doğrulanmış `RESTRICTED` anlık görüntüsü.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proof {
    pub epoch: String,
    pub request_id: u64,
    pub reason: String,
    /// Agent'ın bildirdiği kalan süre. Helper bunu ileri saymaz.
    pub remaining_ms: u64,
    /// Alındığı anda anlık görüntünün yaşı (duvar saati farkı).
    pub age_at_receipt_ms: u64,
}

impl Proof {
    fn key(&self) -> (String, u64) {
        (self.epoch.clone(), self.request_id)
    }
}

/// Bir gözlemin anlamı.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Restricted(Proof),
    /// Güvenilir "kısıtlama yok": `free` veya `disabled`.
    NotRestricted {
        code: &'static str,
        epoch: Option<String>,
    },
    /// Güvenilir durum yok → fail-open. Neden kodu taşır.
    Untrusted(String),
}

/// Bir durumu değerlendirir. `local_wall_ms`: helper'ın duvar saati.
///
/// `RESTRICTED` yalnız şu koşulların **hepsi** sağlanırsa kanıttır: yanıt
/// tutarlı ([`RestrictionStatus::validate`]), dönem etiketi var ve
/// `computed_at_ms` helper'ın saatine [`MAX_SNAPSHOT_SKEW_MS`] içinde.
pub fn judge(status: &RestrictionStatus, local_wall_ms: u64) -> Verdict {
    // `UNSUPPORTED` yalnız helper'ın kendi sınıflandırmasından gelir (eski
    // agent); agent yanıtı olarak geçerli sayılmaz ama anlamı bellidir.
    if status.state == RestrictionState::Unsupported {
        return Verdict::Untrusted("unsupported".into());
    }
    if let Err(code) = status.validate() {
        return Verdict::Untrusted(format!("invalid:{code}"));
    }
    match status.state {
        RestrictionState::Unavailable => Verdict::Untrusted(format!(
            "unavailable:{}",
            status.detail.as_deref().unwrap_or("-")
        )),
        RestrictionState::Unsupported => Verdict::Untrusted("unsupported".into()),
        RestrictionState::Disabled => Verdict::NotRestricted {
            code: "disabled",
            epoch: status.agent_epoch.clone(),
        },
        RestrictionState::Free => Verdict::NotRestricted {
            code: "free",
            epoch: status.agent_epoch.clone(),
        },
        RestrictionState::Restricted => {
            let Some(active) = &status.active else {
                return Verdict::Untrusted("invalid:inconsistent_active".into());
            };
            let Some(epoch) = status.agent_epoch.clone() else {
                return Verdict::Untrusted("missing_epoch".into());
            };
            let skew = local_wall_ms.abs_diff(status.computed_at_ms);
            if skew > MAX_SNAPSHOT_SKEW_MS {
                return Verdict::Untrusted("stale_snapshot".into());
            }
            Verdict::Restricted(Proof {
                epoch,
                request_id: active.request_id,
                reason: active.reason.clone(),
                remaining_ms: active.remaining_ms,
                age_at_receipt_ms: skew,
            })
        }
    }
}

/// Pencerede gösterilecek bilgi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub reason: String,
    pub remaining_ms: u64,
    /// Anlık görüntünün şu anki yaşı (alındığı andaki yaş + o andan beri geçen).
    pub snapshot_age_ms: u64,
    pub request_id: u64,
}

/// UI iş parçacığının uygulaması gereken karar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Desired {
    Show(View),
    /// Pencere gösterilmemeli; neden kodu.
    Hide(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Last {
    None,
    Restricted,
    NotRestricted(&'static str),
    Untrusted(String),
}

/// Ölçümler (kayıt ve testler için).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub polls: u64,
    pub status_replies: u64,
    pub rtt_total_us: u64,
    pub rtt_max_us: u64,
    pub windows_created: u64,
    pub windows_closed: u64,
    pub dismissed_by_user: u64,
}

/// Ekranın karar mantığı. Saat dışarıdan verilir; pencere API'si çağırmaz.
#[derive(Debug)]
pub struct Controller {
    proof: Option<(Proof, Instant)>,
    last: Last,
    /// Son görülen agent dönem etiketi.
    epoch: Option<String>,
    /// Kullanıcının penceresini kapattığı kısıtlama (dönem, istek).
    dismissed: Option<(String, u64)>,
    window_visible: bool,
    pub stats: Stats,
}

impl Default for Controller {
    fn default() -> Self {
        Self::new()
    }
}

impl Controller {
    pub fn new() -> Self {
        Controller {
            proof: None,
            last: Last::None,
            epoch: None,
            dismissed: None,
            window_visible: false,
            stats: Stats::default(),
        }
    }

    /// Sorgu iş parçacığı: yeni gözlem. Dönüş: değerlendirme (kayıt için).
    pub fn observe(&mut self, obs: &Observation, now: Instant, local_wall_ms: u64) -> Verdict {
        self.stats.polls += 1;
        let verdict = match obs {
            Observation::Status { status, rtt } => {
                self.stats.status_replies += 1;
                let us = rtt.as_micros().min(u128::from(u64::MAX)) as u64;
                self.stats.rtt_total_us = self.stats.rtt_total_us.saturating_add(us);
                self.stats.rtt_max_us = self.stats.rtt_max_us.max(us);
                judge(status, local_wall_ms)
            }
            Observation::Disconnected(_) => Verdict::Untrusted("disconnected".into()),
        };
        match &verdict {
            Verdict::Restricted(p) => {
                if self.epoch.as_deref() != Some(p.epoch.as_str()) {
                    let restarted = self.epoch.is_some();
                    self.epoch = Some(p.epoch.clone());
                    self.dismissed = None;
                    if restarted && self.window_visible {
                        // Agent yeniden başladı: açık pencere önceki döneme
                        // aittir. Önce kapanır; yeni dönemin kısıtlaması
                        // ancak sonraki doğrulanmış anlık görüntüyle gösterilir.
                        self.proof = None;
                        self.last = Last::Untrusted("epoch_changed".into());
                        return Verdict::Untrusted("epoch_changed".into());
                    }
                }
                self.last = Last::Restricted;
                self.proof = Some((p.clone(), now));
            }
            Verdict::NotRestricted { code, epoch } => {
                if let Some(e) = epoch {
                    self.epoch = Some(e.clone());
                }
                self.proof = None;
                self.dismissed = None;
                self.last = Last::NotRestricted(code);
            }
            Verdict::Untrusted(reason) => {
                // Önceki RESTRICTED bilgisi tutulmaz.
                self.proof = None;
                self.last = Last::Untrusted(reason.clone());
            }
        }
        verdict
    }

    /// Kanıtın alındığı an (watchdog için); kanıt yoksa `None`.
    pub fn proof_at(&self) -> Option<Instant> {
        self.proof.as_ref().map(|(_, at)| *at)
    }

    /// UI iş parçacığı: şu an ne yapılmalı. Kanıtın yaşı burada da denetlenir;
    /// sorgu iş parçacığı takılsa bile eski kanıtla pencere tutulmaz.
    pub fn desired(&self, now: Instant) -> Desired {
        match &self.proof {
            Some((p, at)) => {
                let since = now.saturating_duration_since(*at);
                if since > MAX_PROOF_AGE {
                    Desired::Hide("proof_expired".into())
                } else if self.dismissed.as_ref() == Some(&p.key()) {
                    Desired::Hide("dismissed_by_user".into())
                } else {
                    Desired::Show(View {
                        reason: p.reason.clone(),
                        remaining_ms: p.remaining_ms,
                        snapshot_age_ms: p
                            .age_at_receipt_ms
                            .saturating_add(since.as_millis() as u64),
                        request_id: p.request_id,
                    })
                }
            }
            None => Desired::Hide(match &self.last {
                Last::None => "no_observation".into(),
                Last::Restricted => "proof_expired".into(),
                Last::NotRestricted(code) => (*code).into(),
                Last::Untrusted(reason) => reason.clone(),
            }),
        }
    }

    pub fn state(&self, now: Instant) -> SurfaceState {
        let show = matches!(self.desired(now), Desired::Show(_));
        match (self.window_visible, show) {
            (true, true) => SurfaceState::Visible,
            (true, false) => SurfaceState::Closing,
            (false, true) => SurfaceState::Hidden,
            (false, false) => {
                let fresh_proof = self
                    .proof
                    .as_ref()
                    .is_some_and(|(_, at)| now.saturating_duration_since(*at) <= MAX_PROOF_AGE);
                match &self.last {
                    Last::NotRestricted(_) => SurfaceState::Hidden,
                    // Kullanıcı kapattı; agent hâlâ güvenilir biçimde RESTRICTED.
                    Last::Restricted if fresh_proof => SurfaceState::Hidden,
                    _ => SurfaceState::Unavailable,
                }
            }
        }
    }

    pub fn window_visible(&self) -> bool {
        self.window_visible
    }

    /// UI iş parçacığı: pencere oluşturuldu ve gösterildi.
    pub fn window_shown(&mut self) {
        if !self.window_visible {
            self.window_visible = true;
            self.stats.windows_created += 1;
        }
    }

    /// UI iş parçacığı: pencere yok edildi.
    pub fn window_hidden(&mut self) {
        if self.window_visible {
            self.window_visible = false;
            self.stats.windows_closed += 1;
        }
    }

    /// Kullanıcı pencereyi kapattı. Agent'ın durumu değişmez; yalnız bu
    /// kısıtlamanın penceresi yeniden açılmaz. Yeni bir kısıtlama (başka
    /// istek veya dönem) yeniden gösterilir.
    pub fn dismissed_by_user(&mut self) {
        self.stats.dismissed_by_user += 1;
        if let Some((p, _)) = &self.proof {
            self.dismissed = Some(p.key());
        }
    }
}

/// Watchdog'un kararı.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchdogAction {
    None,
    /// Pencereye kapatma iletisi gönder (UI iş parçacığı yanıt veriyorsa yeter).
    ForceHide,
    /// Süreci sonlandır: pencere UI iş parçacığına bağlı olmadan kalkar.
    Terminate,
}

/// `os_visible`: işletim sistemine göre pencere görünür mü.
/// `untrusted_for`: taze kanıt olmadan geçen süre (kanıt varsa yaşı).
pub fn watchdog_action(os_visible: bool, untrusted_for: Duration) -> WatchdogAction {
    if !os_visible {
        WatchdogAction::None
    } else if untrusted_for >= WATCHDOG_TERMINATE_AFTER {
        WatchdogAction::Terminate
    } else if untrusted_for >= WATCHDOG_FORCE_HIDE_AFTER {
        WatchdogAction::ForceHide
    } else {
        WatchdogAction::None
    }
}

/// Pencere başlığı.
pub const WINDOW_TITLE: &str = "Kindora kısıtlama prototipi (DEV / TEST)";

fn mm_ss(ms: u64) -> String {
    let secs = ms.div_ceil(1000);
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// Pencerede gösterilen Türkçe tanılama metni.
pub fn render(view: &View) -> String {
    let reason = match view.reason.as_str() {
        "dev_file" => "DEV test isteği",
        "daily_limit" => "günlük süre",
        _ => "bilinmiyor",
    };
    format!(
        "Kindora kısıtlama prototipi\r\n\
         DEV / TEST MODU — gerçek kısıtlama değildir\r\n\r\n\
         Mevcut durum: Kısıtlı (RESTRICTED) — neden: {reason}\r\n\
         Kalan süre: {} (agent'ın bildirdiği)\r\n\
         Bağlantı durumu: agent bağlı, anlık görüntü yaşı {}.{} sn\r\n\r\n\
         Bu pencere yalnız bilgi verir. Hiçbir şeyi engellemez;\r\n\
         istediğiniz zaman kapatabilirsiniz.",
        mm_ss(view.remaining_ms),
        view.snapshot_age_ms / 1000,
        (view.snapshot_age_ms % 1000) / 100,
    )
}

/// Tam boyutlu pencerenin başlığı (P1.E.6B.1).
pub const WINDOW_TITLE_FULL: &str = "Kindora — mola ekranı (DEV / TEST)";

/// Tam boyutlu pencerede gösterilen metin blokları (P1.E.6B.1). Geçici,
/// çocuk dostu metin; nihai Filiz tasarımı değildir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullText {
    /// Açık DEV/test göstergesi.
    pub dev: String,
    pub title: String,
    pub headline: String,
    pub body: String,
    /// Agent'ın bildirdiği kalan süre.
    pub remaining: String,
    /// Yardım ve kurtarma açıklaması.
    pub help: String,
}

impl FullText {
    /// Çizim sırasıyla bloklar.
    pub fn blocks(&self) -> [&str; 6] {
        [
            &self.dev,
            &self.title,
            &self.headline,
            &self.body,
            &self.remaining,
            &self.help,
        ]
    }
}

/// Tam boyutlu pencerenin Türkçe metni. Cezalandırıcı veya korkutucu ifade,
/// yol, kimlik ve teknik ayrıntı içermez.
pub fn render_full(view: &View) -> FullText {
    FullText {
        dev: "DEV / TEST MODU — bu bir deneme ekranıdır, gerçek kısıtlama değildir".into(),
        title: "Kindora".into(),
        headline: "Şimdi mola zamanı".into(),
        body: "Bilgisayar süren şimdilik doldu. Biraz dinlenebilir, su içebilir \
               ya da başka bir şeyle oynayabilirsin."
            .into(),
        remaining: format!("Kalan süre: {}", mm_ss(view.remaining_ms)),
        help: "Yardıma ihtiyacın olursa bir büyüğüne haber ver. Bu pencere hiçbir programı \
               kapatmaz ve hiçbir şeyi engellemez; sağ üstteki X ile kapatılabilir, başka \
               pencereye geçilebilir."
            .into(),
    }
}

/// DEV/CI seçenekleri.
#[derive(Debug, Clone, Default)]
pub struct SurfaceOptions {
    /// Yalnız DEV/CI: pencere birincil monitörün çalışma alanını kaplar
    /// (P1.E.6B.1). `TOPMOST` değildir, odak almaz, kapatılabilir. Varsayılan
    /// (false): normal boyutlu tanılama penceresi.
    pub full_size: bool,
    /// Yalnız DEV/CI: etkin **her** monitörün çalışma alanına ayrı bir pencere
    /// (P1.E.6B.2). Pencereler `full_size` ile aynı biçemdedir (`TOPMOST`
    /// değil, odak almaz, kapatılabilir). `full_size`'ı kapsar.
    pub all_monitors: bool,
    /// Yalnız test: monitör düzeni Windows yerine bu dosyadan okunur
    /// ([`layout::parse_display_file`]). Dosya yoksa veya bozuksa gerçek
    /// monitörler kullanılır. Dosyayı UI iş parçacığı okumaz.
    pub display_file: Option<PathBuf>,
    /// Yalnız test: bu dosya varken UI iş parçacığı ileti işlemez (takılma benzetimi).
    pub stall_ui: Option<PathBuf>,
    /// Yalnız test: bu dosya varken sorgu iş parçacığı sorgu yapmaz.
    pub stall_query: Option<PathBuf>,
    /// Yalnız test: bu dosya varken takılma bayraklarını izleyen tanılama iş
    /// parçacığı takılır (yavaş / donmuş dosya sistemi benzetimi). UI ve sorgu
    /// iş parçacıkları bundan etkilenmemelidir (OBS-016).
    pub stall_diag: Option<PathBuf>,
}

impl SurfaceOptions {
    /// Seçilen görünüm.
    pub fn mode(&self) -> layout::Mode {
        if self.all_monitors {
            layout::Mode::AllMonitors
        } else if self.full_size {
            layout::Mode::FullPrimary
        } else {
            layout::Mode::Normal
        }
    }
}

/// Bağlantı hatasından sonra yeniden bağlanma beklemesi (alt / üst sınır).
const RECONNECT_MIN: Duration = Duration::from_secs(1);
const RECONNECT_MAX: Duration = Duration::from_secs(5);
/// Kimliği doğrulanamayan sunucudan sonra yeniden bağlanma beklemesi.
const UNVERIFIED_RETRY: Duration = Duration::from_secs(5);
/// `UNSUPPORTED` durumunda bağlantının yaşadığını denetleme aralığı (döngü).
const UNSUPPORTED_PING_EVERY: u32 = 10;

/// Agent'tan salt okunur `GET_RESTRICTION` ile durum okuyan kaynak. Kendi
/// bağlantısını kullanır; etkinlik raporlayıcısının bağlantısına dokunmaz ve
/// rapor göndermez (tek raporlayıcı kuralını etkilemez).
///
/// [`HelperConfig::verify_agent_server`] açıksa (ekran rolleri) kimliği
/// doğrulanamayan sunucuya **hiç sorgu gönderilmez** ve yanıtı kullanılmaz:
/// sahte bir sunucunun `RESTRICTED` yanıtı ekran açamaz (fail-open).
pub struct AgentSource {
    cfg: HelperConfig,
    client: Option<Client>,
    backoff: Duration,
    next_connect: Option<Instant>,
    unsupported_polls: u32,
    /// Son kaydedilen doğrulama sonucu (aynı sonuç yinelenince kayıt yazılmaz).
    last_trust_logged: Option<String>,
}

impl AgentSource {
    pub fn new(cfg: HelperConfig) -> Self {
        AgentSource {
            cfg,
            client: None,
            backoff: RECONNECT_MIN,
            next_connect: None,
            unsupported_polls: 0,
            last_trust_logged: None,
        }
    }

    /// Yeni bağlantının sunucusu güvenilir mi? Değilse reddetme kodunu döner.
    fn check_trust(&mut self, client: &Client) -> Result<(), &'static str> {
        if !self.cfg.verify_agent_server {
            return Ok(());
        }
        let pid = client
            .server_pid
            .map_or_else(|| "-".into(), |p| p.to_string());
        let (result, name, key, fields) = match &client.server_trust {
            crate::ServerTrust::Verified => (
                Ok(()),
                "agent_server_verified",
                format!("verified:{pid}"),
                vec![("server_pid", pid)],
            ),
            crate::ServerTrust::Rejected { code, detail } => (
                Err(*code),
                "agent_server_rejected",
                format!("{code}:{detail}"),
                vec![("reason", (*code).to_string()), ("detail", detail.clone())],
            ),
            crate::ServerTrust::NotChecked => (
                Err("not_checked"),
                "agent_server_rejected",
                "not_checked".to_string(),
                vec![("reason", "not_checked".to_string())],
            ),
        };
        // Her doğrulanmış bağlantı kaydedilir (bağlantı sayısı izlenebilsin);
        // yinelenen aynı ret 5 sn'de bir kayıt üretmesin diye bir kez yazılır.
        if result.is_ok() {
            crate::log_event(name, &fields);
            self.last_trust_logged = None;
        } else if self.last_trust_logged.as_deref() != Some(key.as_str()) {
            crate::log_event(name, &fields);
            self.last_trust_logged = Some(key);
        }
        result
    }

    fn lost(&mut self, e: &ClientError) -> Observation {
        self.client = None;
        let wait = if matches!(e, ClientError::Unauthorized) {
            self.cfg.unauthorized_retry
        } else {
            self.backoff
        };
        self.next_connect = Some(Instant::now() + wait);
        self.backoff = (self.backoff * 2).min(RECONNECT_MAX);
        Observation::Disconnected(e.to_string())
    }
}

impl StatusSource for AgentSource {
    fn poll(&mut self) -> Observation {
        if self.client.is_none() {
            // Bağlantı hatasında yoğun yeniden deneme yok.
            if self.next_connect.is_some_and(|t| Instant::now() < t) {
                return Observation::Disconnected("retry_pending".into());
            }
            match Client::connect(&self.cfg) {
                Ok(c) => {
                    if let Err(code) = self.check_trust(&c) {
                        // Bağlantı bırakılır; sunucuya tek bayt gönderilmez.
                        drop(c);
                        self.next_connect = Some(Instant::now() + UNVERIFIED_RETRY);
                        return Observation::Disconnected(format!("agent_unverified:{code}"));
                    }
                    self.client = Some(c);
                    self.unsupported_polls = 0;
                }
                Err(e) => return self.lost(&e),
            }
        }
        let Some(client) = self.client.as_mut() else {
            return Observation::Disconnected("no_client".into());
        };
        let started = Instant::now();
        let result = client.restriction_cycle().and_then(|status| {
            // Eski agent: sorgu bir daha gönderilmez; bağlantının (ve agent'ın)
            // yaşadığı seyrek bir PING ile denetlenir. Kopunca yeni bağlantı
            // yeniden sorar (agent güncellenmiş olabilir).
            if status.state == RestrictionState::Unsupported {
                self.unsupported_polls += 1;
                if self
                    .unsupported_polls
                    .is_multiple_of(UNSUPPORTED_PING_EVERY)
                {
                    client.request(CommandType::Ping)?;
                }
            }
            Ok(status)
        });
        match result {
            Ok(status) => {
                self.backoff = RECONNECT_MIN;
                Observation::Status {
                    status,
                    rtt: started.elapsed(),
                }
            }
            Err(e) => self.lost(&e),
        }
    }
}
