//! Eşleştirme durum makinesi (tek iş parçacığı; ağ çağrıları bloke eder).
//!
//! Kurallar:
//! - Eşleştirilmemiş ve kod istenmemiş cihaz sunucuya **hiçbir şey göndermez**.
//! - Her eşleştirme yeni anahtar kullanır; kapanan eşleştirmenin anahtarı silinir.
//! - Ağ hatası, tanınmayan ya da bozuk yanıt durumu **değiştirmez**. Eşleştirme
//!   yalnız sunucunun açık `device_revoked` yanıtıyla (ya da anahtar kalıcı
//!   olarak yoksa) kalkar. Yerel kurallar ve kullanım verisi bundan etkilenmez.
//! - Durum sunucudan önce diske değil, **sunucu yanıtından sonra** diske yazılır;
//!   yazılamazsa aynı adım yeniden denenir (sunucu yanıtları yinelenebilir).

use crate::protocol::{
    self, check_number, signed_headers, Action, Failure, PairingBody, PairingState, StartBody,
    SyncBody,
};
use crate::store::{CloudStore, Paired, Pending, Phase, StoreError};
use crate::{KeyError, KeyStore, Transport};
use ipc_protocol::pairing::{PairingPhase, PairingStatus};
use serde::Serialize;

const STATUS_POLL_MS: u64 = 3_000;
const SYNC_EVERY_MS: u64 = 5 * 60_000;
const RETRY_MIN_MS: u64 = 5_000;
const RETRY_MAX_MS: u64 = 15 * 60_000;
/// Eşleştirme sürerken geri çekilme kısa tutulur: ebeveyn ekran başındadır.
const RETRY_MAX_PAIRING_MS: u64 = 15_000;
/// İki "kod iste" komutu arasındaki en kısa süre.
const START_GAP_MS: u64 = 5_000;
pub const KEY_NOT_FOUND: &str = "key_not_found";

/// Kayda geçecek olay. Ayrıntı yalnız kod içerir; ad, kimlik, kod, anahtar yok.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub kind: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct CloudConfig {
    /// Sunucu adresi; farklı sunucudaki eşleştirme bu sunucuya gönderilmez.
    pub server: String,
    pub platform: &'static str,
    pub agent_version: String,
    pub device_name: String,
}

pub struct CloudMachine {
    cfg: CloudConfig,
    store: CloudStore,
    keys: Box<dyn KeyStore>,
    transport: Box<dyn Transport>,
    random: fn() -> Option<[u8; 16]>,
    phase: Phase,
    claimed: bool,
    /// Yalnız bellekte.
    code: Option<String>,
    check: Option<String>,
    want_start: bool,
    last_start: Option<u64>,
    /// Sunucu saati − yerel duvar saati; yalnız imza zamanında kullanılır.
    offset_ms: i64,
    next_due: u64,
    failures: u32,
    detail: Option<&'static str>,
    events: Vec<Event>,
}

impl CloudMachine {
    pub fn new(
        cfg: CloudConfig,
        store: CloudStore,
        keys: Box<dyn KeyStore>,
        transport: Box<dyn Transport>,
        random: fn() -> Option<[u8; 16]>,
    ) -> Result<Self, StoreError> {
        let phase = store.phase()?;
        let mut m = CloudMachine {
            cfg,
            store,
            keys,
            transport,
            random,
            phase,
            claimed: false,
            code: None,
            check: None,
            want_start: false,
            last_start: None,
            offset_ms: 0,
            next_due: 0,
            failures: 0,
            detail: None,
            events: vec![],
        };
        m.drop_retired_keys();
        m.check = m
            .key_name()
            .and_then(|k| m.keys.public_key(&k).ok())
            .map(|k| check_number(&k));
        let phase = m.phase_name();
        m.log("CLOUD_STARTED", format!("phase={phase}"));
        Ok(m)
    }

    fn log(&mut self, kind: &'static str, detail: String) {
        self.events.push(Event { kind, detail });
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    fn phase_name(&self) -> &'static str {
        match self.phase {
            Phase::Unpaired => "unpaired",
            Phase::Pending(_) => "pending",
            Phase::Paired(_) => "paired",
        }
    }

    fn key_name(&self) -> Option<String> {
        match &self.phase {
            Phase::Unpaired => None,
            Phase::Pending(p) => Some(p.key_name.clone()),
            Phase::Paired(p) => Some(p.key_name.clone()),
        }
    }

    fn drop_retired_keys(&mut self) {
        for k in self.store.retired_keys() {
            if self.keys.delete(&k).is_ok() {
                let _ = self.store.forget_key(&k);
            }
        }
    }

    /// `START_PAIRING`. Ağ isteği sonraki [`Self::tick`]'te yapılır.
    pub fn request_start(&mut self, mono_ms: u64) -> &'static str {
        if matches!(self.phase, Phase::Paired(_)) {
            return "already_paired";
        }
        if self.want_start
            || self
                .last_start
                .is_some_and(|t| mono_ms.saturating_sub(t) < START_GAP_MS)
        {
            return "throttled";
        }
        self.last_start = Some(mono_ms);
        self.want_start = true;
        self.next_due = mono_ms;
        self.failures = 0;
        self.detail = None;
        "accepted"
    }

    /// `CANCEL_PAIRING`: yalnız bekleyen istek. Eşleştirilmiş cihazı etkilemez.
    pub fn request_cancel(&mut self, wall_ms: u64) -> &'static str {
        let queued = std::mem::take(&mut self.want_start);
        if !matches!(self.phase, Phase::Pending(_)) {
            return if queued { "accepted" } else { "not_pending" };
        }
        self.cancel_remote(wall_ms);
        self.close("cancelled");
        "accepted"
    }

    /// Sunucuya ulaşılamazsa istek orada 10 dakikada kendiliğinden kapanır.
    fn cancel_remote(&mut self, wall_ms: u64) {
        if let Phase::Pending(p) = self.phase.clone() {
            if p.server == self.cfg.server {
                let body = PairingBody {
                    pairing_id: &p.pairing_id,
                };
                let _ = self
                    .send(&p.key_name, Action::PairingCancel, &body, wall_ms)
                    .and_then(|(s, b)| protocol::read_cancel(s, &b).map_err(Problem::Server));
            }
        }
    }

    /// Eşleştirmeyi yerelde kapatır ve anahtarı siler.
    fn close(&mut self, result: &str) {
        let Some(key) = self.key_name() else { return };
        if let Err(e) = self.store.set_unpaired(&key, result) {
            self.detail = Some(e.0);
            return;
        }
        self.phase = Phase::Unpaired;
        self.code = None;
        self.check = None;
        self.claimed = false;
        self.detail = None;
        self.failures = 0;
        self.drop_retired_keys();
        self.log("CLOUD_PAIRING_CLOSED", format!("result={result}"));
    }

    fn send<B: Serialize>(
        &mut self,
        key: &str,
        action: Action,
        body: &B,
        wall_ms: u64,
    ) -> Result<(u16, Vec<u8>), Problem> {
        let body = serde_json::to_vec(body).map_err(|_| Problem::Local("encode_failed"))?;
        // En çok iki deneme: ikincisi yalnız sunucu saatini öğrendikten sonra.
        for attempt in 0..2 {
            let at = wall_ms.saturating_add_signed(self.offset_ms);
            let nonce = (self.random)().ok_or(Problem::Local("random_failed"))?;
            let headers = signed_headers(self.keys.as_ref(), key, action, at, nonce, &body)
                .map_err(Problem::Key)?;
            let r = self
                .transport
                .post(action.as_str(), &headers, &body)
                .map_err(|_| Problem::Offline)?;
            match protocol::read_cancel(r.status, &r.body) {
                Err(Failure::StaleTimestamp(server)) if attempt == 0 => {
                    self.offset_ms = i64::try_from(server)
                        .unwrap_or(i64::MAX)
                        .saturating_sub(i64::try_from(wall_ms).unwrap_or(i64::MAX));
                    self.log("CLOUD_CLOCK_OFFSET", "reason=stale_timestamp".into());
                }
                _ => return Ok((r.status, r.body)),
            }
        }
        Err(Problem::Server(Failure::Unavailable))
    }

    fn failed(&mut self, p: Problem, mono_ms: u64) {
        let code = p.code();
        if self.detail != Some(code) {
            self.log("CLOUD_REQUEST_FAILED", format!("code={code}"));
        }
        self.detail = Some(code);
        let max = if matches!(self.phase, Phase::Paired(_)) {
            RETRY_MAX_MS
        } else {
            RETRY_MAX_PAIRING_MS
        };
        let wait = RETRY_MIN_MS
            .saturating_mul(1 << self.failures.min(8))
            .min(max);
        self.failures = self.failures.saturating_add(1);
        self.next_due = mono_ms + wait;
    }

    fn succeeded(&mut self, mono_ms: u64, wait_ms: u64) {
        if self.failures > 0 {
            self.log("CLOUD_RECOVERED", format!("failures={}", self.failures));
        }
        self.failures = 0;
        self.detail = None;
        self.next_due = mono_ms + wait_ms;
    }

    /// Bir adım. Yapılacak iş yoksa ağ çağrısı yapmaz.
    pub fn tick(&mut self, wall_ms: u64, mono_ms: u64) {
        if self.want_start {
            self.want_start = false;
            self.start(wall_ms, mono_ms);
            return;
        }
        if mono_ms < self.next_due {
            return;
        }
        match self.phase.clone() {
            Phase::Unpaired => {}
            // Başka sunucuya ait kimlik bu sunucuya gönderilmez.
            Phase::Pending(Pending { server, .. }) | Phase::Paired(Paired { server, .. })
                if server != self.cfg.server =>
            {
                self.failed(Problem::Local("server_changed"), mono_ms);
            }
            Phase::Pending(p) => self.poll(&p, wall_ms, mono_ms),
            Phase::Paired(p) => self.sync(p, wall_ms, mono_ms),
        }
    }

    fn start(&mut self, wall_ms: u64, mono_ms: u64) {
        if matches!(self.phase, Phase::Pending(_)) {
            self.cancel_remote(wall_ms);
            self.close("cancelled");
        }
        if !matches!(self.phase, Phase::Unpaired) {
            return;
        }
        match self.try_start(wall_ms) {
            Ok((pending, code, check)) => {
                self.phase = Phase::Pending(pending);
                self.code = Some(code);
                self.check = Some(check);
                self.log("CLOUD_PAIRING_STARTED", String::new());
                self.succeeded(mono_ms, STATUS_POLL_MS);
            }
            Err(p) => {
                self.failed(p, mono_ms);
                self.drop_retired_keys();
            }
        }
    }

    fn try_start(&mut self, wall_ms: u64) -> Result<(Pending, String, String), Problem> {
        let id = (self.random)().ok_or(Problem::Local("random_failed"))?;
        let key_name = format!(
            "KindoraDevice-{}",
            id.iter().map(|b| format!("{b:02x}")).collect::<String>()
        );
        self.store.retire_key(&key_name).map_err(Problem::Store)?;
        let (public, stored) = self.keys.create(&key_name).map_err(Problem::Key)?;
        if stored != key_name {
            self.store.retire_key(&stored).map_err(Problem::Store)?;
            self.store.forget_key(&key_name).map_err(Problem::Store)?;
        }
        let key_name = stored;
        let cfg = self.cfg.clone();
        let body = StartBody {
            public_key: protocol::b64(&public),
            device_name: &cfg.device_name,
            platform: cfg.platform,
            agent_version: &cfg.agent_version,
        };
        let (status, reply) = self.send(&key_name, Action::PairingStart, &body, wall_ms)?;
        let s = protocol::read_start(status, &reply).map_err(Problem::Server)?;
        let pending = Pending {
            server: cfg.server,
            key_name,
            pairing_id: s.pairing_id,
            expires_wall_ms: wall_ms + u64::from(s.expires_in_secs) * 1000,
        };
        self.store.set_pending(&pending).map_err(Problem::Store)?;
        Ok((pending, s.code, check_number(&public)))
    }

    fn poll(&mut self, p: &Pending, wall_ms: u64, mono_ms: u64) {
        let body = PairingBody {
            pairing_id: &p.pairing_id,
        };
        let state = self
            .send(&p.key_name, Action::PairingStatus, &body, wall_ms)
            .and_then(|(s, b)| protocol::read_status(s, &b).map_err(Problem::Server));
        match state {
            Ok(PairingState::Pending) => {
                self.claimed = false;
                self.succeeded(mono_ms, STATUS_POLL_MS);
            }
            Ok(PairingState::Claimed) => {
                self.claimed = true;
                self.code = None; // kod tükendi
                self.succeeded(mono_ms, STATUS_POLL_MS);
            }
            Ok(PairingState::Approved(identity)) => {
                let paired = Paired {
                    server: p.server.clone(),
                    key_name: p.key_name.clone(),
                    identity,
                    paired_wall_ms: wall_ms,
                    last_sync_wall_ms: None,
                    policy_version: 0,
                };
                if let Err(e) = self.store.set_paired(&paired) {
                    self.failed(Problem::Store(e), mono_ms);
                    return;
                }
                self.phase = Phase::Paired(paired);
                self.code = None;
                self.claimed = false;
                self.log("CLOUD_PAIRED", String::new());
                self.succeeded(mono_ms, 0); // hemen ilk eşitleme
            }
            Ok(PairingState::Rejected) => self.close("rejected"),
            Ok(PairingState::Cancelled) => self.close("cancelled"),
            Ok(PairingState::Expired) | Err(Problem::Server(Failure::UnknownPairing)) => {
                self.close("expired")
            }
            Err(Problem::Key(KeyError(KEY_NOT_FOUND))) => self.close("key_lost"),
            Err(e) => self.failed(e, mono_ms),
        }
    }

    fn sync(&mut self, mut p: Paired, wall_ms: u64, mono_ms: u64) {
        let version = self.cfg.agent_version.clone();
        let body = SyncBody {
            agent_version: &version,
        };
        let synced = self
            .send(&p.key_name, Action::Sync, &body, wall_ms)
            .and_then(|(s, b)| protocol::read_sync(s, &b).map_err(Problem::Server));
        match synced {
            Ok(s) if s.device_id == p.identity.device_id => {
                if s.policy_version != p.policy_version {
                    // Yalnız kaydedilir: uzaktan politika uygulaması yoktur.
                    self.log(
                        "CLOUD_POLICY_VERSION_SEEN",
                        format!("version={} applied=false", s.policy_version),
                    );
                }
                p.identity.device_name = s.device_name;
                p.policy_version = s.policy_version;
                p.last_sync_wall_ms = Some(wall_ms);
                match self.store.set_paired(&p) {
                    Ok(()) => {
                        self.phase = Phase::Paired(p);
                        self.succeeded(mono_ms, SYNC_EVERY_MS);
                    }
                    Err(e) => self.failed(Problem::Store(e), mono_ms),
                }
            }
            Ok(_) => self.failed(Problem::Server(Failure::InvalidReply), mono_ms),
            Err(Problem::Server(Failure::DeviceRevoked)) => self.close("revoked"),
            Err(Problem::Key(KeyError(KEY_NOT_FOUND))) => self.close("key_lost"),
            Err(e) => self.failed(e, mono_ms),
        }
    }

    pub fn status(&self, wall_ms: u64) -> PairingStatus {
        let mut s = PairingStatus::inactive(PairingPhase::Unpaired, self.detail);
        s.computed_at_ms = wall_ms;
        s.last_result = self.store.last_result();
        match &self.phase {
            Phase::Unpaired if self.want_start => s.phase = PairingPhase::Starting,
            Phase::Unpaired => {}
            Phase::Pending(p) => {
                let left = p.expires_wall_ms.saturating_sub(wall_ms).min(3_600_000) / 1000;
                s.phase = if self.claimed {
                    PairingPhase::Claimed
                } else {
                    PairingPhase::Pending
                };
                s.expires_in_secs = Some(left as u32);
                s.code = self.code.clone().filter(|_| left > 0);
                s.check_number = self.check.clone();
                s.device_name = Some(self.cfg.device_name.clone());
            }
            Phase::Paired(p) => {
                s.phase = PairingPhase::Paired;
                s.device_name = Some(p.identity.device_name.clone());
                s.family_name = Some(p.identity.family_name.clone());
                s.child_name = Some(p.identity.child_name.clone());
                s.last_sync_ms = p.last_sync_wall_ms;
            }
        }
        s
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Problem {
    Offline,
    Local(&'static str),
    Key(KeyError),
    Store(StoreError),
    Server(Failure),
}

impl Problem {
    fn code(&self) -> &'static str {
        match self {
            Problem::Offline => "offline",
            Problem::Local(c) => c,
            Problem::Key(_) => "key_unavailable",
            Problem::Store(e) => e.0,
            Problem::Server(f) => f.code(),
        }
    }
}
