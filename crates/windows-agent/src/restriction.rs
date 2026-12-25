//! Kindora kısıtlama durumunun agent içindeki çalışma zamanı (P1.E.5A,
//! ADR-0016 §16).
//!
//! **Bu aşamada `Restricted` yalnız agent'ın iç durumudur.** Ekran, pencere,
//! oturum kilidi, girdi müdahalesi ve IPC komutu yoktur; durum yalnız olay
//! kayıtlarında (`lifecycle_events`) ve `restriction_state` satırında görünür.
//!
//! Özellik varsayılan **kapalıdır** ([`crate::screen_time::ScreenTimeConfig::restriction`]
//! `None`). Açıkken:
//!
//! - Agent başlangıçta hiçbir zaman kısıtlama uygulamaz; önceki süreçten kalan
//!   etkin kayıt yeni çalışma döneminde `epoch_changed` ile kalkar.
//! - Kısıtlama yalnız agent'ın **kendi klasöründeki**, güven denetiminden
//!   geçen DEV denetim dosyasıyla başlar ([`restriction_control::load`]). Yol
//!   IPC'den veya kullanıcıdan alınmaz.
//! - Her istek en çok bir kez işlenir (kalıcı yüksek su işareti).
//! - Kalıcı depo, şema v2, çalışma dönemi kimliği veya işaret kaydı yoksa
//!   özellik kapalı kalır (fail-open); kullanım süresi ölçümü etkilenmez.

use ipc_protocol::{ActiveRestriction, RestrictionState, RestrictionStatus};
use restriction::{
    ClockEpoch, ExternalRelease, RestrictionEvent, RestrictionPolicy, RestrictionSnapshot,
    RestrictionTransition, SnapshotState, TimeSample,
};
use restriction_control::{ControlRequest, FileError};
use restriction_store::{
    ControlAction, ControlSubmission, MigrationOutcome, PersistedMachine, RestrictionStore,
    SubmitOutcome, SCHEMA_V1, SCHEMA_V2,
};
use screen_time::engine::LifecycleEvent;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Denetim isteğinin kaynağı. Üretimde [`TrustedFileSource`]; testlerde sahte.
pub trait ControlSource: Send + Sync + std::fmt::Debug {
    fn load(&self, dir: &Path) -> Result<Option<ControlRequest>, FileError>;
}

/// P1.E.4 güven denetimi (sahip, DACL, bağlantı, gerçek yol, kilitli okuma).
#[derive(Debug)]
pub struct TrustedFileSource;

impl ControlSource for TrustedFileSource {
    fn load(&self, dir: &Path) -> Result<Option<ControlRequest>, FileError> {
        restriction_control::load(dir)
    }
}

/// Çalışma dönemi kimliği üreticisi. `None`: üretilemedi → özellik kapalı.
pub trait EpochSource: Send + Sync + std::fmt::Debug {
    fn generate(&self) -> Option<u64>;
}

/// İşletim sisteminin rastgele sayı üretecinden 64 bit. PID veya saat
/// kullanılmaz: PID'ler yeniden kullanılır, saat geri alınabilir.
#[derive(Debug)]
pub struct OsRandomEpoch;

impl EpochSource for OsRandomEpoch {
    fn generate(&self) -> Option<u64> {
        // 0 "kimlik yok" anlamına gelebileceği için kullanılmaz.
        (0..4)
            .filter_map(|_| crate::platform::random_u64())
            .find(|v| *v != 0)
    }
}

#[derive(Debug, Clone)]
pub struct RestrictionConfig {
    /// Denetim dosyasının okunacağı **tek** klasör: agent'ın kurulum klasörü.
    pub control_dir: PathBuf,
    /// Olağan yoklama aralığı.
    pub poll_every: Duration,
    /// Dosya meşgulken kısa yeniden deneme aralığı ve en çok deneme sayısı.
    pub busy_retry_every: Duration,
    pub max_busy_retries: u32,
    /// v1 veritabanının (doğrulanmış yedekten sonra) v2'ye geçirilmesine izin.
    /// Yalnız açıkça verilen DEV/CI bayrağıyla `true` olur.
    pub allow_migration: bool,
    /// Yedeğin yazılacağı klasör; `None`: veritabanının klasörü.
    pub backup_dir: Option<PathBuf>,
    pub source: Arc<dyn ControlSource>,
    pub epoch: Arc<dyn EpochSource>,
}

impl RestrictionConfig {
    pub fn new(control_dir: PathBuf, allow_migration: bool) -> Self {
        RestrictionConfig {
            control_dir,
            poll_every: Duration::from_secs(5),
            busy_retry_every: Duration::from_secs(1),
            max_busy_retries: 3,
            allow_migration,
            backup_dir: None,
            source: Arc::new(TrustedFileSource),
            epoch: Arc::new(OsRandomEpoch),
        }
    }

    /// Agent'ın kendi klasörüyle; klasör belirlenemezse `None` (özellik kapalı).
    pub fn beside_exe(allow_migration: bool) -> Option<Self> {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .map(|dir| Self::new(dir, allow_migration))
    }
}

/// Komut satırı bayrakları (`--dev-restriction`, `--dev-restriction-migrate`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RestrictionFlags {
    pub enabled: bool,
    pub migrate: bool,
    /// `--dev-parent-policy` (P2.A): yerel ebeveyn politika yazma kapısı.
    /// Kısıtlama bayraklarından bağımsızdır.
    pub parent_policy: bool,
}

impl RestrictionFlags {
    /// Servis modu: süreç argümanlarından (`service` sözcüğünden sonra).
    /// Bilinmeyen argüman hata sayılır; özellik sessizce açılmaz.
    pub fn from_service_args(args: &[String]) -> Result<Self, String> {
        let mut flags = RestrictionFlags::default();
        for a in args {
            match a.as_str() {
                "--dev-restriction" => flags.enabled = true,
                "--dev-restriction-migrate" => flags.migrate = true,
                "--dev-parent-policy" => flags.parent_policy = true,
                other => return Err(format!("bilinmeyen argüman: {other}")),
            }
        }
        Ok(flags)
    }

    /// `Ok(None)`: politika yazma kapısı kapalı (varsayılan).
    pub fn parent_policy_config(
        self,
    ) -> Result<Option<crate::policy_admin::ParentPolicyConfig>, String> {
        if !self.parent_policy {
            return Ok(None);
        }
        crate::policy_admin::ParentPolicyConfig::beside_exe()
            .map(Some)
            .ok_or_else(|| "agent klasörü belirlenemedi".to_string())
    }

    /// `Ok(None)`: özellik kapalı (varsayılan).
    pub fn config(self) -> Result<Option<RestrictionConfig>, String> {
        if self.migrate && !self.enabled {
            return Err("--dev-restriction-migrate yalnız --dev-restriction ile kullanılır".into());
        }
        if !self.enabled {
            return Ok(None);
        }
        RestrictionConfig::beside_exe(self.migrate)
            .map(Some)
            .ok_or_else(|| "agent klasörü belirlenemedi".to_string())
    }
}

/// Özelliğin kapalı kalma nedenleri (olay kaydında görünür).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisabledReason {
    NoPersistentStore,
    EpochUnavailable,
    StoreOpenFailed,
    MigrationNotEnabled,
    BackupFailed,
    MigrationFailed,
    UnsupportedSchema,
}

impl DisabledReason {
    pub fn as_str(self) -> &'static str {
        match self {
            DisabledReason::NoPersistentStore => "no_persistent_store",
            DisabledReason::EpochUnavailable => "epoch_unavailable",
            DisabledReason::StoreOpenFailed => "store_open_failed",
            DisabledReason::MigrationNotEnabled => "migration_not_enabled",
            DisabledReason::BackupFailed => "backup_failed",
            DisabledReason::MigrationFailed => "migration_failed",
            DisabledReason::UnsupportedSchema => "unsupported_schema",
        }
    }
}

enum State {
    Disabled(DisabledReason),
    Active(Box<PersistedMachine>),
}

/// Son yoklamanın özeti: aynı sonuç yinelendiğinde olay yazılmaz.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PollNote {
    Rejected(String),
    Busy,
    Replayed(u64),
    LedgerUnavailable,
}

pub struct RestrictionRuntime {
    cfg: RestrictionConfig,
    state: State,
    epoch: Option<ClockEpoch>,
    next_poll: Option<Instant>,
    busy_retries: u32,
    last_note: Option<PollNote>,
}

fn event(wall_ms: u64, kind: &'static str, detail: String) -> LifecycleEvent {
    LifecycleEvent {
        wall_ms,
        kind,
        detail,
    }
}

fn describe(e: &RestrictionEvent) -> String {
    match e {
        RestrictionEvent::Applied {
            reason,
            request_id,
            requested_secs,
            hard_deadline_wall_ms,
        } => format!(
            "reason={} request_id={request_id} secs={requested_secs} hard_deadline_wall_ms={hard_deadline_wall_ms}",
            reason.as_str()
        ),
        RestrictionEvent::Released {
            reason,
            consumed_ms,
        } => format!("reason={} consumed_ms={consumed_ms}", reason.as_str()),
        RestrictionEvent::ApplyRejected { reason, request_id } => {
            format!("reason={} request_id={request_id}", reason.as_str())
        }
        RestrictionEvent::Resumed {
            epoch_changed,
            charged_downtime_ms,
            remaining_ms,
        } => format!(
            "epoch_changed={epoch_changed} charged_downtime_ms={charged_downtime_ms} remaining_ms={remaining_ms}"
        ),
        RestrictionEvent::SessionChanged { from, to } => format!("from={from:?} to={to:?}"),
    }
}

fn lifecycle(t: &RestrictionTransition, wall_ms: u64) -> Vec<LifecycleEvent> {
    t.events
        .iter()
        .map(|e| event(wall_ms, e.kind(), describe(e)))
        .collect()
}

/// Reddin makine tarafından ayrıştırılabilir kodu. Dosya içeriği, yol veya
/// kimlik bilgisi **içermez**.
fn rejection_code(e: &FileError) -> String {
    match e {
        FileError::Parse(p) => format!("{}:{}", e.code(), p.code()),
        FileError::DirInsecure(r) | FileError::FileInsecure(r) => {
            format!("{}:{}", e.code(), r.code())
        }
        _ => e.code().to_string(),
    }
}

impl RestrictionRuntime {
    /// Özelliği başlatır. Hiçbir koşulda kısıtlama **uygulamaz**.
    ///
    /// `db_path`: kullanım süresi deposunun kalıcı dosyası (`None`: bellek içi).
    pub fn start(
        cfg: RestrictionConfig,
        db_path: Option<&Path>,
        wall_ms: u64,
        mono_ms: u64,
    ) -> (Self, Vec<LifecycleEvent>) {
        let mut events = vec![];
        let mut rt = RestrictionRuntime {
            cfg,
            state: State::Disabled(DisabledReason::NoPersistentStore),
            epoch: None,
            next_poll: None,
            busy_retries: 0,
            last_note: None,
        };
        match rt.open(db_path, wall_ms, mono_ms, &mut events) {
            Ok(machine) => {
                events.push(event(
                    wall_ms,
                    "RESTRICTION_ENABLED",
                    format!(
                        "epoch={:016x} last_request_id={} ledger_readable={} poll_secs={}",
                        rt.epoch.map_or(0, |e| e.0),
                        machine.last_request_id(),
                        machine.ledger_readable(),
                        rt.cfg.poll_every.as_secs()
                    ),
                ));
                rt.state = State::Active(Box::new(machine));
            }
            Err(reason) => {
                events.push(event(
                    wall_ms,
                    "RESTRICTION_DISABLED",
                    format!("reason={}", reason.as_str()),
                ));
                rt.state = State::Disabled(reason);
            }
        }
        (rt, events)
    }

    fn open(
        &mut self,
        db_path: Option<&Path>,
        wall_ms: u64,
        mono_ms: u64,
        events: &mut Vec<LifecycleEvent>,
    ) -> Result<PersistedMachine, DisabledReason> {
        // Kalıcı depo yoksa kısıtlama da yok (ADR-0016 §4).
        let db_path = db_path.ok_or(DisabledReason::NoPersistentStore)?;
        // Dönem kimliği olmadan zaman kanıtı eksiktir.
        let epoch = ClockEpoch(
            self.cfg
                .epoch
                .generate()
                .filter(|v| *v != 0)
                .ok_or(DisabledReason::EpochUnavailable)?,
        );
        self.epoch = Some(epoch);
        let mut store = RestrictionStore::open(db_path).map_err(|e| {
            events.push(event(wall_ms, "RESTRICTION_STORE_ERROR", e.to_string()));
            DisabledReason::StoreOpenFailed
        })?;
        match store.schema_version() {
            Ok(SCHEMA_V2) => {}
            Ok(SCHEMA_V1) => {
                if !self.cfg.allow_migration {
                    return Err(DisabledReason::MigrationNotEnabled);
                }
                // Önce doğrulanmış yedek; yedek yoksa geçiş de yok.
                let dir = self
                    .cfg
                    .backup_dir
                    .clone()
                    .or_else(|| db_path.parent().map(Path::to_path_buf))
                    .ok_or(DisabledReason::BackupFailed)?;
                let name = db_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("kindora.db");
                let target = dir.join(format!("{name}.pre-v2-{wall_ms}.bak"));
                let backup = store.backup_v1(&target).map_err(|e| {
                    events.push(event(wall_ms, "DB_BACKUP_FAILED", e.to_string()));
                    DisabledReason::BackupFailed
                })?;
                events.push(event(
                    wall_ms,
                    "DB_BACKUP_CREATED",
                    format!(
                        "file={} content_hash={}",
                        backup
                            .path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("-"),
                        backup.content_hash
                    ),
                ));
                match store.migrate() {
                    Ok(MigrationOutcome::Migrated | MigrationOutcome::AlreadyCurrent) => {
                        events.push(event(wall_ms, "DB_MIGRATED", "from=1 to=2".into()));
                    }
                    Err(e) => {
                        events.push(event(wall_ms, "DB_MIGRATION_FAILED", e.to_string()));
                        return Err(DisabledReason::MigrationFailed);
                    }
                }
            }
            Ok(other) => {
                events.push(event(
                    wall_ms,
                    "RESTRICTION_STORE_ERROR",
                    format!("schema_version={other}"),
                ));
                return Err(DisabledReason::UnsupportedSchema);
            }
            Err(e) => {
                events.push(event(wall_ms, "RESTRICTION_STORE_ERROR", e.to_string()));
                return Err(DisabledReason::StoreOpenFailed);
            }
        }
        let now = TimeSample {
            wall_ms: Some(wall_ms),
            mono_ms: Some(mono_ms),
            epoch: Some(epoch),
            resumed_from_suspend: false,
        };
        // Varsayılan politika: dönemler arası devam yok. Önceki süreçten kalan
        // etkin kayıt burada `epoch_changed` ile kalkar.
        let (machine, t) = PersistedMachine::restore(store, RestrictionPolicy::DEFAULT, &now);
        events.extend(lifecycle(&t, wall_ms));
        if !machine.ledger_readable() {
            events.push(event(
                wall_ms,
                "RESTRICTION_LEDGER_UNREADABLE",
                "requests are refused until the record is repaired".into(),
            ));
        }
        Ok(machine)
    }

    pub fn disabled_reason(&self) -> Option<DisabledReason> {
        match &self.state {
            State::Disabled(r) => Some(*r),
            State::Active(_) => None,
        }
    }

    pub fn is_restricted(&self) -> bool {
        matches!(&self.state, State::Active(m) if m.machine().is_restricted())
    }

    pub fn epoch(&self) -> Option<ClockEpoch> {
        self.epoch
    }

    pub fn last_request_id(&self) -> Option<u64> {
        match &self.state {
            State::Active(m) => Some(m.last_request_id()),
            State::Disabled(_) => None,
        }
    }

    /// İç durumun ham görünümü (testler). IPC'ye [`Self::ipc_status`] açılır.
    pub fn snapshot(&self, wall_ms: u64, mono_ms: u64) -> Option<RestrictionSnapshot> {
        match &self.state {
            State::Active(m) => Some(m.machine().snapshot(&self.sample(wall_ms, mono_ms, false))),
            State::Disabled(_) => None,
        }
    }

    /// `GET_RESTRICTION` için durum (P1.E.5B). Tek bir zaman örneğinden
    /// hesaplanır; durum, kalan süre ve son tarih birbiriyle tutarlıdır.
    /// Dosya yolu, veritabanı yolu, tam dönem kimliği veya SID içermez.
    pub fn ipc_status(&self, wall_ms: u64, mono_ms: u64) -> RestrictionStatus {
        // Dönem kimliğinin yalnız üst 32 biti: yeniden başlatmayı ayırt etmeye yeter.
        let agent_epoch = self.epoch.map(|e| format!("{:08x}", (e.0 >> 32) as u32));
        let mut status = match &self.state {
            State::Disabled(reason) => RestrictionStatus::inactive(
                RestrictionState::Disabled,
                Some(reason.as_str()),
                wall_ms,
            ),
            State::Active(m) => {
                let snap = m.machine().snapshot(&self.sample(wall_ms, mono_ms, false));
                let detail = (!m.ledger_readable()).then_some("ledger_unreadable");
                let mut s = RestrictionStatus::inactive(RestrictionState::Free, detail, wall_ms);
                if let SnapshotState::Restricted {
                    reason,
                    request_id,
                    remaining_ms,
                    hard_deadline_wall_ms,
                    ..
                } = snap.state
                {
                    s.state = RestrictionState::Restricted;
                    s.active = Some(ActiveRestriction {
                        reason: reason.as_str().into(),
                        request_id,
                        remaining_ms,
                        hard_deadline_ms: hard_deadline_wall_ms,
                    });
                }
                // Önceki kısıtlamanın bitiş nedeni; sürenin nedeni `active.reason`.
                s.last_release_reason = snap.last_release.map(|r| r.as_str().to_owned());
                s
            }
        };
        status.agent_epoch = agent_epoch;
        status
    }

    fn sample(&self, wall_ms: u64, mono_ms: u64, resumed: bool) -> TimeSample {
        TimeSample {
            wall_ms: Some(wall_ms),
            mono_ms: Some(mono_ms),
            epoch: self.epoch,
            resumed_from_suspend: resumed,
        }
    }

    /// Aynı sonuç yinelenirse olay yazılmaz (sınırsız hata kaydı olmaz).
    fn note(&mut self, note: PollNote) -> bool {
        if self.last_note.as_ref() == Some(&note) {
            return false;
        }
        self.last_note = Some(note);
        true
    }

    /// Bir adım: süreyi ilerletir ve zamanı geldiyse denetim dosyasını yoklar.
    pub fn tick(
        &mut self,
        now: Instant,
        wall_ms: u64,
        mono_ms: u64,
        resumed: bool,
    ) -> Vec<LifecycleEvent> {
        let sample = self.sample(wall_ms, mono_ms, resumed);
        let poll_due = self.next_poll.is_none_or(|at| now >= at);
        let mut notes: Vec<PollNote> = vec![];
        let mut reset_note = false;
        let mut events = vec![];
        let State::Active(machine) = &mut self.state else {
            return events;
        };
        // 1) Zaman: süre dolması, saat sapması, uyku → serbest bırakma.
        events.extend(lifecycle(&machine.tick(&sample), wall_ms));
        if !poll_due {
            return events;
        }
        // 2) Denetim dosyası.
        let mut next = self.cfg.poll_every;
        match self.cfg.source.load(&self.cfg.control_dir) {
            Ok(None) => {
                self.busy_retries = 0;
                reset_note = true;
                // ADR-0016 §4: dosya kaldırıldıysa etkin kısıtlama kalkar.
                if machine.machine().is_restricted() {
                    let t = machine.release(ExternalRelease::Admin, &sample);
                    events.push(event(
                        wall_ms,
                        "RESTRICTION_CONTROL_REMOVED",
                        "control file removed".into(),
                    ));
                    events.extend(lifecycle(&t, wall_ms));
                }
            }
            Ok(Some(request)) => {
                self.busy_retries = 0;
                let (request_id, action, name) = match request {
                    ControlRequest::Apply {
                        request_id,
                        duration_secs,
                    } => (request_id, ControlAction::Apply { duration_secs }, "apply"),
                    ControlRequest::Release { request_id } => {
                        (request_id, ControlAction::Release, "release")
                    }
                };
                match machine.submit(&ControlSubmission { request_id, action }, &sample) {
                    SubmitOutcome::Replayed { last_request_id } => {
                        // Süren kısıtlamanın kendi dosyası olağandır; yalnız
                        // artık etkisiz kalan (eski) istek bir kez kaydedilir.
                        if !machine.machine().is_restricted() {
                            notes.push(PollNote::Replayed(request_id));
                            if self.last_note != Some(PollNote::Replayed(request_id)) {
                                events.push(event(
                                    wall_ms,
                                    "RESTRICTION_REQUEST_REPLAYED",
                                    format!(
                                        "request_id={request_id} last_request_id={last_request_id} action={name}"
                                    ),
                                ));
                            }
                        } else {
                            reset_note = true;
                        }
                    }
                    SubmitOutcome::LedgerUnavailable => {
                        notes.push(PollNote::LedgerUnavailable);
                        if self.last_note != Some(PollNote::LedgerUnavailable) {
                            events.push(event(
                                wall_ms,
                                "RESTRICTION_REQUEST_REFUSED",
                                format!("request_id={request_id} reason=ledger_unreadable"),
                            ));
                        }
                    }
                    SubmitOutcome::Processed(t) => {
                        reset_note = true;
                        events.push(event(
                            wall_ms,
                            "RESTRICTION_REQUEST_PROCESSED",
                            format!("request_id={request_id} action={name}"),
                        ));
                        events.extend(lifecycle(&t, wall_ms));
                        if let Some(e) = machine.last_error().filter(|_| machine.storage_dirty()) {
                            events.push(event(wall_ms, "RESTRICTION_STORE_ERROR", e.to_string()));
                        }
                    }
                }
            }
            Err(FileError::FileBusy) if self.busy_retries < self.cfg.max_busy_retries => {
                // Yazar dosyayı henüz kapatmadı: sınırlı sayıda kısa deneme.
                self.busy_retries += 1;
                next = self.cfg.busy_retry_every;
                notes.push(PollNote::Busy);
                if self.last_note != Some(PollNote::Busy) {
                    events.push(event(
                        wall_ms,
                        "RESTRICTION_CONTROL_BUSY",
                        "control file is open for writing; retrying".into(),
                    ));
                }
            }
            Err(FileError::FileBusy) => {
                // Kısa denemeler tükendi: olağan aralığa dönülür. Geçici durum
                // olduğu için etkin kısıtlama değiştirilmez (süre zaten sınırlı).
                notes.push(PollNote::Busy);
            }
            Err(e) => {
                self.busy_retries = 0;
                let code = rejection_code(&e);
                notes.push(PollNote::Rejected(code.clone()));
                if self.last_note != Some(PollNote::Rejected(code.clone())) {
                    events.push(event(
                        wall_ms,
                        "RESTRICTION_DEV_REJECTED",
                        format!("code={code}"),
                    ));
                }
                // ADR-0016 §4: bozuk/güvensiz dosya kısıtlama başlatamaz; etkin
                // kısıtlama varsa kalkar.
                if machine.machine().is_restricted() {
                    let t = machine.release(ExternalRelease::InvalidControl, &sample);
                    events.extend(lifecycle(&t, wall_ms));
                }
            }
        }
        self.next_poll = Some(now + next);
        if reset_note {
            self.last_note = None;
        }
        for n in notes {
            self.note(n);
        }
        events
    }
}
