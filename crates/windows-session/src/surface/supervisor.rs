//! Kısıtlama ekranı **gözetmeni** (P1.E.6B.0, ADR-0016 §19).
//!
//! Ekran artık `kindora-helper activity` sürecinde değil, ayrı ve
//! sonlandırılabilir bir `kindora-helper surface` sürecinde yaşar. Bu modül
//! `activity` içinde çalışan gözetmendir:
//!
//! - Agent'a **kendi** salt okunur bağlantısıyla `GET_RESTRICTION` sorar
//!   (etkinlik raporu göndermez; tek raporlayıcı kuralına dokunmaz).
//! - Yalnız taze, doğrulanmış `RESTRICTED` kanıtı varken bir ekran süreci
//!   başlatır. Ekran süreci pencereyi **kendi** agent sorgusuna göre gösterir;
//!   denetim kanalında "göster" veya "açık tut" komutu **yoktur**.
//! - Ekran sürecini dışarıdan izler (kalp atışı) ve şu durumlarda **sonlandırır**:
//!   gözetmenin kanıtı kayboldu, kalp atışı kesildi (süreç tamamen donmuş
//!   olabilir), UI iş parçacığı yanıt vermiyor, kalp atışı bozuk.
//! - Yalnız kendi başlattığı süreci, elindeki süreç tanıtıcısıyla yönetir; PID
//!   ile süreç aramaz, başka süreçlere dokunmaz.
//!
//! Karar mantığı ([`Policy`]) platformdan bağımsızdır ve saat dışarıdan verilir.
//! Süreç işlemleri ([`run`]) standart kitaplıkla yapılır; Windows'a özgü tek
//! parça, ekran sürecini gözetmenin ömrüne bağlayan Job Object'tir
//! (bkz. `process`).

use super::{judge, Observation, StatusSource, Verdict, POLL_INTERVAL};
use crate::log_event;
use ipc_protocol::now_ms;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Ekran sürecinin çıkış kodları.
pub mod exit_code {
    /// Pencere gösterildi ve kapanması gerekti (kısıtlama bitti / kanıt yok).
    pub const HIDDEN: i32 = 0;
    /// Kullanıcı pencereyi kapattı.
    pub const DISMISSED: i32 = 20;
    /// Başlangıç süresinde ekran sürecinin kendi kanıtı oluşmadı; pencere açılmadı.
    pub const NO_PROOF: i32 = 21;
    /// Gözetmen gitti veya sustu (fail-open: pencere kalmaz).
    pub const SUPERVISOR_LOST: i32 = 22;
    /// Süreç bir gözetmen tarafından başlatılmadı veya el sıkışma geçersiz.
    pub const UNSUPERVISED: i32 = 23;
    /// Bu Windows oturumunda başka bir ekran süreci çalışıyor.
    pub const ALREADY_RUNNING: i32 = 24;
    /// Bu platformda / oturumda ekran desteklenmiyor.
    pub const UNSUPPORTED: i32 = 25;
    /// Pencere altyapısı başlatılamadı.
    pub const START_FAILED: i32 = 26;
    /// Süreç içi watchdog (E.6A) kendi sürecini sonlandırdı.
    pub const WATCHDOG: i32 = super::super::WATCHDOG_EXIT_CODE as i32;
}

/// Ekran sürecinin kalp atışı aralığı.
pub const HEARTBEAT_INTERVAL: Duration = Duration::from_millis(500);
/// Kalp atışı bu süre gelmezse ekran süreci sonlandırılır (süreç donmuş olabilir).
pub const HEARTBEAT_TIMEOUT: Duration = Duration::from_secs(3);
/// Pencere görünürken UI iş parçacığı bu süre yanıt vermezse süreç sonlandırılır.
pub const UI_STALL_KILL_AFTER: Duration = Duration::from_secs(3);
/// Gözetmenin son doğrulanmış `RESTRICTED` kanıtı bu süreden eskiyse ekran
/// süreci sonlandırılır. Sağlıklı ekran süreci kendi kanıtı 4 sn eskiyince
/// (`MAX_PROOF_AGE`) zaten kapanır; bu sınır kapanmayan süreç içindir.
pub const PROOF_LOSS_KILL_AFTER: Duration = Duration::from_secs(5);
/// Yeni süreç yalnız bu kadar taze kanıtla başlatılır.
pub const SPAWN_PROOF_MAX_AGE: Duration = Duration::from_secs(2);
/// Yeni süreç ilk kalp atışını bu sürede göndermelidir.
pub const START_GRACE: Duration = Duration::from_secs(5);
/// Ekran süreci, kendi kanıtı bu sürede oluşmazsa pencere açmadan çıkar.
pub const CHILD_PROOF_WAIT: Duration = Duration::from_secs(6);
/// Gözetmenin ekran sürecine "yaşıyorum" satırı gönderme aralığı.
pub const PING_INTERVAL: Duration = Duration::from_secs(1);
/// Ekran süreci gözetmenden bu süre satır almazsa kendiliğinden çıkar
/// (gözetmen süreci donmuş olabilir).
pub const SUPERVISOR_SILENCE_EXIT: Duration = Duration::from_secs(5);
/// Ekran süreci ilk satırı (el sıkışma) bu sürede almalıdır.
pub const HELLO_TIMEOUT: Duration = Duration::from_secs(3);
/// İki başlatma arasındaki en kısa süre ve erken biten süreçler için üst sınır.
pub const RESPAWN_MIN: Duration = Duration::from_secs(2);
pub const RESPAWN_MAX: Duration = Duration::from_secs(30);
/// Bu süreden uzun yaşayan süreç "kararlı" sayılır; bekleme sıfırlanır.
pub const STABLE_AFTER: Duration = Duration::from_secs(10);
/// Bir pencere süresinde en çok bu kadar süreç başlatılır (yeniden başlatma fırtınası yok).
pub const SPAWN_WINDOW: Duration = Duration::from_secs(60);
pub const MAX_SPAWNS_PER_WINDOW: usize = 6;
/// Durdurulurken ekran sürecine kendiliğinden çıkması için tanınan süre.
pub const STOP_GRACE: Duration = Duration::from_millis(1_500);
/// Gözetmen döngüsünün adımı.
pub const SUPERVISOR_TICK: Duration = Duration::from_millis(100);

/// El sıkışma değeri: 32 onaltılık karakter.
pub fn valid_nonce(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Ekran sürecinin bildirdiği anlık durum. Yalnız kilitsiz okunan değerlerdir;
/// UI veya sorgu iş parçacığı takılsa da gönderilebilir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heartbeat {
    pub seq: u64,
    /// İşletim sistemine göre pencere görünür mü.
    pub visible: bool,
    /// UI iş parçacığının son adımından beri geçen süre.
    pub ui_age_ms: u64,
    /// Ekran sürecinin kendi kanıtının yaşı; kanıt yoksa `None`.
    pub proof_age_ms: Option<u64>,
}

pub fn encode_heartbeat(nonce: &str, hb: &Heartbeat) -> String {
    format!(
        "hb {nonce} {} {} {} {}",
        hb.seq,
        u8::from(hb.visible),
        hb.ui_age_ms,
        hb.proof_age_ms
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into())
    )
}

/// Kalp atışı satırını çözer. El sıkışma değeri eşleşmeyen veya biçimi bozuk
/// satır reddedilir.
pub fn parse_heartbeat(nonce: &str, line: &str) -> Result<Heartbeat, &'static str> {
    let mut it = line.split(' ');
    if it.next() != Some("hb") {
        return Err("not_a_heartbeat");
    }
    if it.next() != Some(nonce) {
        return Err("wrong_nonce");
    }
    let seq = it
        .next()
        .and_then(|v| v.parse().ok())
        .ok_or("bad_sequence")?;
    let visible = match it.next() {
        Some("0") => false,
        Some("1") => true,
        _ => return Err("bad_visible"),
    };
    let ui_age_ms = it.next().and_then(|v| v.parse().ok()).ok_or("bad_ui_age")?;
    let proof_age_ms = match it.next() {
        Some("-") => None,
        Some(v) => Some(v.parse().map_err(|_| "bad_proof_age")?),
        None => return Err("bad_proof_age"),
    };
    if it.next().is_some() {
        return Err("trailing_fields");
    }
    Ok(Heartbeat {
        seq,
        visible,
        ui_age_ms,
        proof_age_ms,
    })
}

/// Gözetmenden ekran sürecine giden satır.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupervisorLine {
    Hello(String),
    Ping(u64),
}

pub fn encode_hello(nonce: &str) -> String {
    format!("hello {nonce}")
}

pub fn encode_ping(nonce: &str, seq: u64) -> String {
    format!("ping {nonce} {seq}")
}

/// `nonce`: el sıkışmadan sonra beklenen değer (`None`: henüz el sıkışılmadı;
/// yalnız `hello` kabul edilir). Kanal yalnız "gözetmen yaşıyor" bilgisini
/// taşır; pencereyi gösteren veya açık tutan bir satır türü yoktur.
pub fn parse_supervisor_line(
    nonce: Option<&str>,
    line: &str,
) -> Result<SupervisorLine, &'static str> {
    let mut it = line.split(' ');
    match (it.next(), nonce) {
        (Some("hello"), None) => {
            let n = it.next().filter(|n| valid_nonce(n)).ok_or("bad_nonce")?;
            if it.next().is_some() {
                return Err("trailing_fields");
            }
            Ok(SupervisorLine::Hello(n.to_string()))
        }
        (Some("ping"), Some(expected)) => {
            if it.next() != Some(expected) {
                return Err("wrong_nonce");
            }
            let seq = it
                .next()
                .and_then(|v| v.parse().ok())
                .ok_or("bad_sequence")?;
            if it.next().is_some() {
                return Err("trailing_fields");
            }
            Ok(SupervisorLine::Ping(seq))
        }
        (Some("hello"), Some(_)) => Err("repeated_hello"),
        (Some("ping"), None) => Err("ping_before_hello"),
        _ => Err("unknown_line"),
    }
}

/// Ekran sürecinin neden sonlandırıldığı.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KillReason {
    /// Gözetmenin `RESTRICTED` kanıtı [`PROOF_LOSS_KILL_AFTER`] süresince yok.
    ProofLost,
    /// Agent yeniden başladı: çalışan süreç önceki döneme aittir.
    EpochChanged,
    /// Kalp atışı kesildi (süreç donmuş veya çıkış borusu kapanmış olabilir).
    HeartbeatLost,
    /// Pencere görünür ama UI iş parçacığı yanıt vermiyor.
    UiStalled,
    /// Kalp atışı bozuk, yanlış el sıkışma değerli veya sırası geri gitti.
    BadHeartbeat,
    /// Süreç başladı ama hiç kalp atışı göndermedi.
    NeverStarted,
    /// Gözetmen duruyor.
    Stopping,
}

impl KillReason {
    pub fn as_str(self) -> &'static str {
        match self {
            KillReason::ProofLost => "proof_lost",
            KillReason::EpochChanged => "epoch_changed",
            KillReason::HeartbeatLost => "heartbeat_lost",
            KillReason::UiStalled => "ui_stalled",
            KillReason::BadHeartbeat => "bad_heartbeat",
            KillReason::NeverStarted => "never_started",
            KillReason::Stopping => "stopping",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    Spawn,
    Kill(KillReason),
}

/// Kısıtlamanın kimliği: (agent dönemi, istek).
type Key = (String, u64);

#[derive(Debug)]
struct ChildView {
    started: Instant,
    key: Key,
    last_hb: Option<(Instant, Heartbeat)>,
    bad: Option<&'static str>,
}

/// Sayaçlar (kayıt ve testler için).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SupervisorStats {
    pub polls: u64,
    pub spawns: u64,
    pub exits: u64,
    pub kills: u64,
    pub heartbeats: u64,
    pub rejected_heartbeats: u64,
    /// Aynı sürecin ardışık iki kalp atışı arasındaki en uzun süre (ms).
    pub hb_gap_max_ms: u64,
    /// 1 sn'yi aşan kalp atışı aralığı sayısı (beklenen aralık 500 ms).
    pub hb_gaps_over_1s: u64,
    /// Pencere görünürken bildirilen en yüksek UI yaşı (ms).
    pub ui_age_max_ms: u64,
}

/// Gözetmenin karar mantığı. Süreç işlemi yapmaz.
#[derive(Debug)]
pub struct Policy {
    proof: Option<(Key, Instant)>,
    /// Son doğrulanmış `RESTRICTED` anı; kanıt kaybolunca silinmez (süre ölçümü).
    last_proof_at: Option<Instant>,
    dismissed: Option<Key>,
    child: Option<ChildView>,
    next_spawn: Option<Instant>,
    backoff: Duration,
    recent_spawns: VecDeque<Instant>,
    pub stats: SupervisorStats,
}

impl Default for Policy {
    fn default() -> Self {
        Self::new()
    }
}

impl Policy {
    pub fn new() -> Self {
        Policy {
            proof: None,
            last_proof_at: None,
            dismissed: None,
            child: None,
            next_spawn: None,
            backoff: RESPAWN_MIN,
            recent_spawns: VecDeque::new(),
            stats: SupervisorStats::default(),
        }
    }

    /// Gözetmenin kendi agent sorgusunun değerlendirmesi. Güvenilmeyen her
    /// gözlem önceki `RESTRICTED` kanıtını hemen siler.
    pub fn observe(&mut self, verdict: &Verdict, now: Instant) {
        self.stats.polls += 1;
        match verdict {
            Verdict::Restricted(p) => {
                self.proof = Some(((p.epoch.clone(), p.request_id), now));
                self.last_proof_at = Some(now);
            }
            Verdict::NotRestricted { .. } => {
                self.proof = None;
                self.dismissed = None;
            }
            Verdict::Untrusted(_) => self.proof = None,
        }
    }

    pub fn has_child(&self) -> bool {
        self.child.is_some()
    }

    /// Gözetmenin kanıtı var mı (taze olması ayrıca denetlenir).
    pub fn has_proof(&self) -> bool {
        self.proof.is_some()
    }

    /// Bir ekran süreci başlatıldı.
    pub fn child_spawned(&mut self, now: Instant) {
        let key = self
            .proof
            .as_ref()
            .map(|(k, _)| k.clone())
            .unwrap_or_default();
        self.child = Some(ChildView {
            started: now,
            key,
            last_hb: None,
            bad: None,
        });
        self.stats.spawns += 1;
        self.recent_spawns.push_back(now);
    }

    /// Ekran sürecinden bir satır geldi.
    pub fn heartbeat(&mut self, hb: Result<Heartbeat, &'static str>, now: Instant) {
        let Some(child) = self.child.as_mut() else {
            return;
        };
        match hb {
            Ok(hb)
                if child
                    .last_hb
                    .as_ref()
                    .is_none_or(|(_, last)| hb.seq > last.seq) =>
            {
                if let Some((at, _)) = &child.last_hb {
                    let gap = now.saturating_duration_since(*at).as_millis() as u64;
                    self.stats.hb_gap_max_ms = self.stats.hb_gap_max_ms.max(gap);
                    if gap > 1_000 {
                        self.stats.hb_gaps_over_1s += 1;
                    }
                }
                if hb.visible {
                    self.stats.ui_age_max_ms = self.stats.ui_age_max_ms.max(hb.ui_age_ms);
                }
                child.last_hb = Some((now, hb));
                self.stats.heartbeats += 1;
            }
            Ok(_) => {
                child.bad = Some("sequence_not_increasing");
                self.stats.rejected_heartbeats += 1;
            }
            Err(code) => {
                child.bad = Some(code);
                self.stats.rejected_heartbeats += 1;
            }
        }
    }

    /// Bozuk kalp atışının nedeni (kayıt için).
    pub fn bad_heartbeat(&self) -> Option<&'static str> {
        self.child.as_ref().and_then(|c| c.bad)
    }

    /// Son kalp atışının özeti (kayıt için): sonlandırma kararının hangi
    /// değerlere dayandığı sonradan görülebilsin.
    pub fn last_heartbeat_summary(&self, now: Instant) -> Option<String> {
        let (at, hb) = self.child.as_ref()?.last_hb.as_ref()?;
        Some(format!(
            "seq={} hb_age_ms={} visible={} ui_age_ms={} proof_age_ms={}",
            hb.seq,
            now.saturating_duration_since(*at).as_millis(),
            hb.visible,
            hb.ui_age_ms,
            hb.proof_age_ms
                .map_or_else(|| "-".into(), |v| v.to_string()),
        ))
    }

    /// Ekran süreci bitti (kendiliğinden veya sonlandırılarak).
    pub fn child_exited(&mut self, code: Option<i32>, now: Instant) {
        let Some(child) = self.child.take() else {
            return;
        };
        self.stats.exits += 1;
        if code == Some(exit_code::DISMISSED) {
            // Kullanıcı bu kısıtlamanın penceresini kapattı: aynı kısıtlama
            // için yeniden süreç başlatılmaz. Agent'ın durumu değişmez.
            self.dismissed = Some(
                self.proof
                    .as_ref()
                    .map(|(k, _)| k.clone())
                    .unwrap_or(child.key),
            );
        }
        let lived = now.saturating_duration_since(child.started);
        let orderly = matches!(
            code,
            Some(exit_code::HIDDEN) | Some(exit_code::DISMISSED) | Some(exit_code::NO_PROOF)
        );
        self.backoff = if orderly || lived >= STABLE_AFTER {
            RESPAWN_MIN
        } else {
            (self.backoff * 2).min(RESPAWN_MAX)
        };
        let mut next = now + self.backoff;
        // Pencere başına sınır: ne olursa olsun süreç fırtınası olmaz.
        while self
            .recent_spawns
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) > SPAWN_WINDOW)
        {
            self.recent_spawns.pop_front();
        }
        if self.recent_spawns.len() >= MAX_SPAWNS_PER_WINDOW {
            if let Some(oldest) = self.recent_spawns.front() {
                next = next.max(*oldest + SPAWN_WINDOW);
            }
        }
        self.next_spawn = Some(next);
    }

    /// Bir sonraki başlatmanın en erken anı (testler ve kayıt).
    pub fn next_spawn_at(&self) -> Option<Instant> {
        self.next_spawn
    }

    /// Şu an ne yapılmalı.
    pub fn decide(&self, now: Instant) -> Action {
        let since = |t: Instant| now.saturating_duration_since(t);
        if let Some(child) = &self.child {
            if child.bad.is_some() {
                return Action::Kill(KillReason::BadHeartbeat);
            }
            if let Some(((epoch, _), _)) = &self.proof {
                if *epoch != child.key.0 {
                    return Action::Kill(KillReason::EpochChanged);
                }
            }
            if self
                .last_proof_at
                .is_none_or(|t| since(t) > PROOF_LOSS_KILL_AFTER)
            {
                return Action::Kill(KillReason::ProofLost);
            }
            return match &child.last_hb {
                None if since(child.started) > START_GRACE => {
                    Action::Kill(KillReason::NeverStarted)
                }
                None => Action::None,
                Some((at, _)) if since(*at) > HEARTBEAT_TIMEOUT => {
                    Action::Kill(KillReason::HeartbeatLost)
                }
                Some((_, hb))
                    if hb.visible && hb.ui_age_ms > UI_STALL_KILL_AFTER.as_millis() as u64 =>
                {
                    Action::Kill(KillReason::UiStalled)
                }
                Some(_) => Action::None,
            };
        }
        match &self.proof {
            Some((key, at))
                if since(*at) <= SPAWN_PROOF_MAX_AGE
                    && self.dismissed.as_ref() != Some(key)
                    && self.next_spawn.is_none_or(|t| now >= t) =>
            {
                Action::Spawn
            }
            _ => Action::None,
        }
    }
}

/// Başlatılmış ekran süreci ve onu gözetmenin ömrüne bağlayan nesne.
pub struct Launched {
    pub child: Child,
    /// Düşürülünce süreç (hâlâ yaşıyorsa) işletim sistemi tarafından
    /// sonlandırılır (Windows: `KILL_ON_JOB_CLOSE` Job Object tanıtıcısı).
    /// Gözetmen süreci ölürse tanıtıcı kendiliğinden kapanır.
    pub lifetime: Option<Box<dyn Send>>,
}

/// Ekran sürecini başlatan taraf. Süreç `stdin` ve `stdout` borularıyla
/// başlatılmalıdır (denetim kanalı; başka süreç bu uçlara erişemez).
pub trait Launcher: Send {
    fn launch(&mut self) -> std::io::Result<Launched>;
}

/// Gözetmenin rastgele el sıkışma değeri kaynağı.
pub type NonceSource = Box<dyn FnMut() -> std::io::Result<String> + Send>;

enum Event {
    Verdict(Verdict, Instant),
    Line(u64, String, Instant),
}

struct Running {
    generation: u64,
    child: Child,
    stdin: Option<ChildStdin>,
    nonce: String,
    last_ping: Instant,
    ping_seq: u64,
    _lifetime: Option<Box<dyn Send>>,
}

/// Çalışan gözetmen. Düşerken ekran sürecini durdurur.
pub struct SupervisorHandle {
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<SupervisorStats>>,
}

impl SupervisorHandle {
    /// Gözetmeni durdurur; ekran süreci varsa kapanır veya sonlandırılır.
    pub fn stop(mut self) -> SupervisorStats {
        self.finish().unwrap_or_default()
    }

    fn finish(&mut self) -> Option<SupervisorStats> {
        self.shutdown.store(true, Ordering::SeqCst);
        self.thread.take().and_then(|t| t.join().ok())
    }
}

impl Drop for SupervisorHandle {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

/// Gözetmeni başlatır. Başlangıçta ekran süreci **yoktur**.
pub fn start(
    source: Box<dyn StatusSource>,
    launcher: Box<dyn Launcher>,
    nonce: NonceSource,
) -> std::io::Result<SupervisorHandle> {
    let shutdown = Arc::new(AtomicBool::new(false));
    let flag = shutdown.clone();
    let thread = thread::Builder::new()
        .name("surface-supervisor".into())
        .spawn(move || run(source, launcher, nonce, &flag))?;
    Ok(SupervisorHandle {
        shutdown,
        thread: Some(thread),
    })
}

fn query_thread(mut source: Box<dyn StatusSource>, tx: Sender<Event>, shutdown: Arc<AtomicBool>) {
    while !shutdown.load(Ordering::SeqCst) {
        let started = Instant::now();
        let verdict = match source.poll() {
            Observation::Status { status, .. } => judge(&status, now_ms()),
            // Kimliği doğrulanamayan sunucu ayrı adlandırılır (kayıtta görünür);
            // karar aynıdır: güvenilir durum yok.
            Observation::Disconnected(e) if e.starts_with("agent_unverified") => {
                Verdict::Untrusted("agent_unverified".into())
            }
            Observation::Disconnected(_) => Verdict::Untrusted("disconnected".into()),
        };
        if tx.send(Event::Verdict(verdict, Instant::now())).is_err() {
            return;
        }
        let end = started + POLL_INTERVAL.max(Duration::from_millis(100));
        while Instant::now() < end && !shutdown.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(25));
        }
    }
}

fn label(v: &Verdict) -> String {
    match v {
        Verdict::Restricted(p) => format!("restricted:{}", p.request_id),
        Verdict::NotRestricted { code, .. } => (*code).to_string(),
        Verdict::Untrusted(reason) => format!("untrusted:{reason}"),
    }
}

/// Süreci, elimizdeki tanıtıcıyla sonlandırır ve bitmesini bekler.
fn kill_and_reap(child: &mut Child) -> Option<i32> {
    let _ = child.kill();
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(10)),
            _ => return None,
        }
    }
}

/// Gözetmen döngüsü. IPC ayrı iş parçacığındadır: agent sorgusu takılsa da
/// ekran süreci izlenmeye devam eder; sorgu takılırsa gözetmenin kanıtı
/// eskir ve ekran süreci sonlandırılır (fail-open).
fn run(
    source: Box<dyn StatusSource>,
    mut launcher: Box<dyn Launcher>,
    mut nonce: NonceSource,
    shutdown: &Arc<AtomicBool>,
) -> SupervisorStats {
    log_event(
        "supervisor_started",
        &[
            (
                "heartbeat_timeout_ms",
                HEARTBEAT_TIMEOUT.as_millis().to_string(),
            ),
            (
                "proof_loss_kill_ms",
                PROOF_LOSS_KILL_AFTER.as_millis().to_string(),
            ),
            (
                "ui_stall_kill_ms",
                UI_STALL_KILL_AFTER.as_millis().to_string(),
            ),
        ],
    );
    let (tx, rx): (Sender<Event>, Receiver<Event>) = mpsc::channel();
    let query = {
        let (tx, flag) = (tx.clone(), shutdown.clone());
        thread::Builder::new()
            .name("surface-supervisor-query".into())
            .spawn(move || query_thread(source, tx, flag))
            .ok()
    };
    let mut policy = Policy::new();
    let mut running: Option<Running> = None;
    let mut generation = 0u64;
    let mut last_label = String::new();
    let mut last_stats = Instant::now();
    let started = Instant::now();

    while !shutdown.load(Ordering::SeqCst) {
        // 1. Olaylar (agent değerlendirmeleri, ekran sürecinin satırları).
        while let Ok(event) = rx.try_recv() {
            match event {
                Event::Verdict(v, at) => {
                    let l = label(&v);
                    if l != last_label {
                        log_event("supervisor_observed", &[("verdict", l.clone())]);
                        last_label = l;
                    }
                    policy.observe(&v, at);
                }
                Event::Line(g, line, at) => {
                    if let Some(r) = running.as_ref().filter(|r| r.generation == g) {
                        policy.heartbeat(parse_heartbeat(&r.nonce, line.trim_end()), at);
                    }
                }
            }
        }
        let now = Instant::now();

        // 2. Ekran süreci kendiliğinden bitti mi?
        if let Some(r) = running.as_mut() {
            if let Ok(Some(status)) = r.child.try_wait() {
                let code = status.code();
                log_event(
                    "surface_process_exited",
                    &[
                        ("pid", r.child.id().to_string()),
                        (
                            "code",
                            code.map(|c| c.to_string()).unwrap_or_else(|| "-".into()),
                        ),
                        ("by", "itself".into()),
                    ],
                );
                policy.child_exited(code, now);
                running = None;
            }
        }

        // 3. Karar.
        match policy.decide(now) {
            Action::None => {}
            Action::Spawn => match nonce().and_then(|n| launcher.launch().map(|l| (n, l))) {
                Ok((n, mut launched)) => {
                    generation += 1;
                    let pid = launched.child.id();
                    let mut stdin = launched.child.stdin.take();
                    // El sıkışma: yalnız bu sürecin aldığı değer kalp
                    // atışlarında geri gelmelidir.
                    let hello_ok = stdin
                        .as_mut()
                        .is_some_and(|s| writeln!(s, "{}", encode_hello(&n)).is_ok());
                    if let Some(out) = launched.child.stdout.take() {
                        let (tx, g) = (tx.clone(), generation);
                        let _ = thread::Builder::new()
                            .name("surface-supervisor-reader".into())
                            .spawn(move || {
                                for line in BufReader::new(out).lines().map_while(Result::ok) {
                                    if tx.send(Event::Line(g, line, Instant::now())).is_err() {
                                        return;
                                    }
                                }
                            });
                    }
                    policy.child_spawned(now);
                    log_event(
                        "surface_process_started",
                        &[
                            ("pid", pid.to_string()),
                            ("generation", generation.to_string()),
                            ("hello_sent", hello_ok.to_string()),
                            (
                                "bound_to_supervisor",
                                launched.lifetime.is_some().to_string(),
                            ),
                        ],
                    );
                    running = Some(Running {
                        generation,
                        child: launched.child,
                        stdin,
                        nonce: n,
                        last_ping: now,
                        ping_seq: 0,
                        _lifetime: launched.lifetime,
                    });
                }
                Err(e) => {
                    log_event("surface_process_start_failed", &[("error", e.to_string())]);
                    // Başarısız başlatma da bekleme süresine tabidir.
                    policy.child_spawned(now);
                    policy.child_exited(None, now);
                }
            },
            Action::Kill(reason) => {
                if let Some(mut r) = running.take() {
                    let pid = r.child.id();
                    let last_hb = policy.last_heartbeat_summary(now);
                    // Önce sonlandır: süreç yanıt vermiyor olabilir; kanalın
                    // kapanmasını fark etmesi beklenmez.
                    let code = kill_and_reap(&mut r.child);
                    drop(r.stdin.take());
                    policy.stats.kills += 1;
                    let mut fields = vec![
                        ("pid", pid.to_string()),
                        ("reason", reason.as_str().to_string()),
                        (
                            "code",
                            code.map(|c| c.to_string()).unwrap_or_else(|| "-".into()),
                        ),
                    ];
                    if let Some(bad) = policy.bad_heartbeat() {
                        fields.push(("detail", bad.to_string()));
                    }
                    if let Some(hb) = last_hb {
                        fields.push(("last_heartbeat", hb));
                    }
                    log_event("surface_process_killed", &fields);
                    policy.child_exited(code, Instant::now());
                } else {
                    policy.child_exited(None, now);
                }
            }
        }

        // 4. Gözetmenin yaşadığını ekran sürecine bildir.
        if let Some(r) = running.as_mut() {
            if now.saturating_duration_since(r.last_ping) >= PING_INTERVAL {
                r.last_ping = now;
                r.ping_seq += 1;
                let line = encode_ping(&r.nonce, r.ping_seq);
                if let Some(s) = r.stdin.as_mut() {
                    let _ = writeln!(s, "{line}");
                }
            }
        }

        if last_stats.elapsed() >= Duration::from_secs(30) {
            last_stats = Instant::now();
            log_stats(&policy, started);
        }
        thread::sleep(SUPERVISOR_TICK);
    }

    // Durma: ekran süreci bırakılmaz. Önce kanal kapatılır (süreç kendiliğinden
    // çıkar), çıkmazsa sonlandırılır.
    if let Some(mut r) = running.take() {
        let pid = r.child.id();
        drop(r.stdin.take());
        let end = Instant::now() + STOP_GRACE;
        let (code, by) = loop {
            match r.child.try_wait() {
                Ok(Some(status)) => break (status.code(), "itself"),
                Ok(None) if Instant::now() < end => thread::sleep(Duration::from_millis(20)),
                _ => {
                    policy.stats.kills += 1;
                    break (kill_and_reap(&mut r.child), "supervisor");
                }
            }
        };
        log_event(
            "surface_process_exited",
            &[
                ("pid", pid.to_string()),
                (
                    "code",
                    code.map(|c| c.to_string()).unwrap_or_else(|| "-".into()),
                ),
                ("by", by.into()),
                ("reason", KillReason::Stopping.as_str().into()),
            ],
        );
        policy.child_exited(code, Instant::now());
    }
    drop(rx);
    if let Some(q) = query {
        let end = Instant::now() + Duration::from_secs(5);
        while !q.is_finished() && Instant::now() < end {
            thread::sleep(Duration::from_millis(10));
        }
        if q.is_finished() {
            let _ = q.join();
        }
    }
    log_stats(&policy, started);
    log_event("supervisor_stopped", &[]);
    policy.stats
}

fn log_stats(policy: &Policy, started: Instant) {
    let s = policy.stats;
    log_event(
        "supervisor_stats",
        &[
            ("polls", s.polls.to_string()),
            ("spawns", s.spawns.to_string()),
            ("exits", s.exits.to_string()),
            ("kills", s.kills.to_string()),
            ("heartbeats", s.heartbeats.to_string()),
            ("rejected_heartbeats", s.rejected_heartbeats.to_string()),
            ("hb_gap_max_ms", s.hb_gap_max_ms.to_string()),
            ("hb_gaps_over_1s", s.hb_gaps_over_1s.to_string()),
            ("ui_age_max_ms", s.ui_age_max_ms.to_string()),
            ("uptime_ms", started.elapsed().as_millis().to_string()),
        ],
    );
}

/// İşletim sisteminin rastgele sayı üretecinden el sıkışma değeri.
pub fn os_nonce() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    #[cfg(unix)]
    {
        use std::io::Read;
        std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Security::Cryptography::{
            BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        };
        // SAFETY: tampon ve uzunluk tutarlı; sistem üreteci kullanılır.
        let status = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status < 0 {
            return Err(std::io::Error::other(format!(
                "BCryptGenRandom failed: {status:#x}"
            )));
        }
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
