//! Kısıtlama çekirdeğinin veri türleri: zaman örneği, politika, nedenler,
//! durum, olaylar ve geçiş sonucu.

use serde::{Deserialize, Serialize};

/// Varsayılan kısıtlama süresi (ADR-0016 D-3).
pub const DEFAULT_DURATION_SECS: u32 = 600;
/// Mutlak üst sınır. Politika bunu yükseltemez.
pub const MAX_DURATION_SECS: u32 = 1800;
/// Duvar saati ile monoton saat arasındaki kabul edilen sapma (ADR-0016 D-7).
pub const CLOCK_SKEW_TOLERANCE_MS: u64 = 60_000;

/// Monoton saatin sürekliliğini tanımlayan çalışma dönemi kimliği.
///
/// Aynı kimlik = aynı monoton saat alanı (değerler karşılaştırılabilir).
/// Monoton saatin sıfırlanmış olabileceği her durumda (süreç yeniden
/// başlaması, işletim sistemi yeniden başlatması) çağıran **farklı** bir kimlik
/// vermelidir. Karar (ADR-0016 §14): dönem agent süreç ömrüdür; her agent
/// süreci benzersiz yeni bir kimlik kullanır ve PID tek başına kimlik sayılmaz
/// (PID'ler yeniden kullanılır). Kimliğin üretimi agent entegrasyonuna aittir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClockEpoch(pub u64);

/// Bir andaki zaman kanıtı. Alanlardan biri `None` ise kanıt eksiktir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimeSample {
    /// Duvar saati (Unix ms, UTC).
    pub wall_ms: Option<u64>,
    /// `epoch` alanındaki monoton saat (ms).
    pub mono_ms: Option<u64>,
    pub epoch: Option<ClockEpoch>,
    /// Önceki örnekten bu yana sistem uykudan döndü (işletim sistemi bildirimi).
    pub resumed_from_suspend: bool,
}

/// Enjekte edilebilir zaman kaynağı. Üretimde agent'ın platform katmanı,
/// testlerde benzetimli saat uygular.
pub trait TimeSource {
    fn sample(&self) -> TimeSample;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyError {
    DefaultNotPositive,
    MaxAboveAbsoluteLimit,
    DefaultAboveMax,
}

/// Süre ve zaman kuralları. Mutlak sınırlar ([`MAX_DURATION_SECS`]) aşılamaz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestrictionPolicy {
    default_secs: u32,
    max_secs: u32,
    skew_tolerance_ms: u64,
    resume_across_epoch: bool,
}

impl RestrictionPolicy {
    /// ADR-0016 değerleri: 600 sn varsayılan, 1800 sn üst sınır, 60 sn sapma.
    ///
    /// Çalışma dönemi değişince kısıtlama **serbest bırakılır**
    /// (`resume_across_epoch = false`; kullanıcı kararı, ADR-0016 §14). Dönem
    /// agent süreç ömrüne bağlıdır: süreç yeniden başlarsa kısıtlama sürmez.
    pub const DEFAULT: RestrictionPolicy = RestrictionPolicy {
        default_secs: DEFAULT_DURATION_SECS,
        max_secs: MAX_DURATION_SECS,
        skew_tolerance_ms: CLOCK_SKEW_TOLERANCE_MS,
        resume_across_epoch: false,
    };

    pub fn new(
        default_secs: u32,
        max_secs: u32,
        skew_tolerance_ms: u64,
        resume_across_epoch: bool,
    ) -> Result<Self, PolicyError> {
        if default_secs == 0 {
            return Err(PolicyError::DefaultNotPositive);
        }
        if max_secs > MAX_DURATION_SECS {
            return Err(PolicyError::MaxAboveAbsoluteLimit);
        }
        if default_secs > max_secs {
            return Err(PolicyError::DefaultAboveMax);
        }
        Ok(RestrictionPolicy {
            default_secs,
            max_secs,
            skew_tolerance_ms,
            resume_across_epoch,
        })
    }

    pub fn default_secs(&self) -> u32 {
        self.default_secs
    }
    pub fn max_secs(&self) -> u32 {
        self.max_secs
    }
    pub fn skew_tolerance_ms(&self) -> u64 {
        self.skew_tolerance_ms
    }
    /// `false` (varsayılan): çalışma dönemi değişince (yeniden başlatma)
    /// kısıtlama her zaman serbest bırakılır ([`ReleaseReason::EpochChanged`]).
    /// `true`: duvar saati kanıtıyla devam eder; yalnız açıkça seçilirse.
    pub fn resume_across_epoch(&self) -> bool {
        self.resume_across_epoch
    }
}

impl Default for RestrictionPolicy {
    fn default() -> Self {
        RestrictionPolicy::DEFAULT
    }
}

/// Kısıtlamanın neden uygulandığı.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RestrictionReason {
    /// Yönetici DEV denetim dosyası.
    DevFile,
    /// Günlük limit doldu (yalnız açık DEV bayrağıyla).
    DailyLimit,
}

impl RestrictionReason {
    pub fn as_str(self) -> &'static str {
        match self {
            RestrictionReason::DevFile => "dev_file",
            RestrictionReason::DailyLimit => "daily_limit",
        }
    }
}

/// Kısıtlamanın neden kalktığı. `Expired` ve `AdminRelease` dışındakiler
/// fail-open kararlarıdır.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseReason {
    /// İstenen süre monoton saatle tüketildi.
    Expired,
    /// Yönetici serbest bıraktı (DEV `release`).
    AdminRelease,
    /// Kaldırma betiği.
    Uninstall,
    /// Duvar saati mutlak son tarihe ulaştı.
    HardDeadlineReached,
    /// Duvar ve monoton saat arasındaki sapma eşiği aştı (ileri veya geri).
    ClockChanged,
    /// Duvar saati kısıtlamanın başlangıcından veya son gözlemden öncesine döndü.
    ClockBackwards,
    /// Aynı çalışma döneminde monoton saat geri gitti (sıfırlanmış saat).
    MonotonicRegressed,
    /// Zaman kanıtı eksik (duvar saati, monoton saat veya çalışma dönemi yok).
    TimeEvidenceLost,
    /// Çalışma dönemi değişti ve politika dönemler arası devamı kapattı.
    EpochChanged,
    /// Süre sayacı taştı.
    CounterOverflow,
    /// Kayıtlı durum kendi içinde tutarsız.
    InconsistentState,
    /// Kayıtlı durum çözümlenemedi (bozuk, eksik alan, bilinmeyen alan).
    InvalidSerializedState,
    /// Kayıtlı durumun sürümü tanınmıyor.
    UnknownStateVersion,
    /// Kısıtlama sürerken geçersiz bir istek geldi.
    InvalidRequest,
    /// Depolama kurtarıldı veya kalıcı değil.
    StorageRecovered,
    /// Kurtarılamayan iç tutarlılık hatası.
    InternalError,
}

impl ReleaseReason {
    pub fn as_str(self) -> &'static str {
        match self {
            ReleaseReason::Expired => "expired",
            ReleaseReason::AdminRelease => "dev_release",
            ReleaseReason::Uninstall => "uninstall",
            ReleaseReason::HardDeadlineReached => "hard_deadline",
            ReleaseReason::ClockChanged => "clock_changed",
            ReleaseReason::ClockBackwards => "clock_backwards",
            ReleaseReason::MonotonicRegressed => "monotonic_regressed",
            ReleaseReason::TimeEvidenceLost => "time_evidence_lost",
            ReleaseReason::EpochChanged => "epoch_changed",
            ReleaseReason::CounterOverflow => "counter_overflow",
            ReleaseReason::InconsistentState => "inconsistent_state",
            ReleaseReason::InvalidSerializedState => "invalid_serialized_state",
            ReleaseReason::UnknownStateVersion => "unknown_state_version",
            ReleaseReason::InvalidRequest => "invalid_request",
            ReleaseReason::StorageRecovered => "storage_recovered",
            ReleaseReason::InternalError => "fail_open",
        }
    }

    /// Süre dolması ve yönetici eylemi dışındaki her neden fail-open'dır.
    pub fn is_fail_open(self) -> bool {
        !matches!(
            self,
            ReleaseReason::Expired | ReleaseReason::AdminRelease | ReleaseReason::Uninstall
        )
    }
}

/// Çekirdeğin dışından istenebilen serbest bırakmalar. Süre dolması gibi
/// nedenler dışarıdan beyan edilemez; onları yalnız zaman modeli üretir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalRelease {
    Admin,
    /// Denetim dosyası bozuk veya güvensiz (ADR-0016 §4): etkin kısıtlama kalkar.
    InvalidControl,
    Uninstall,
    StorageRecovered,
    InternalError,
}

/// Kısıtlama isteği. `duration_secs` güvenilmeyen girdidir (DEV dosyası).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApplyRequest {
    pub reason: RestrictionReason,
    /// İsteğin kimliği (DEV dosyası sürümü). Aynı kimlikle tekrar idempotenttir.
    pub request_id: u64,
    /// `None`: politika varsayılanı.
    pub duration_secs: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectReason {
    DurationNotPositive,
    DurationAboveMaximum,
    /// Süre veya son tarih hesabı taşıyor.
    DurationOverflow,
    /// Kısıtlama zaman kanıtı olmadan başlatılamaz.
    TimeEvidenceMissing,
    /// Başka bir kısıtlama sürüyor; yenisi onu uzatamaz veya değiştiremez.
    AlreadyRestricted,
}

impl RejectReason {
    pub fn as_str(self) -> &'static str {
        match self {
            RejectReason::DurationNotPositive => "duration_not_positive",
            RejectReason::DurationAboveMaximum => "duration_above_maximum",
            RejectReason::DurationOverflow => "duration_overflow",
            RejectReason::TimeEvidenceMissing => "time_evidence_missing",
            RejectReason::AlreadyRestricted => "already_restricted",
        }
    }
}

/// Geçerli bir kısıtlama. Alanlar dışarıdan değiştirilemez; `hard_deadline`
/// uygulandığı anda hesaplanır ve bir daha artmaz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restricted {
    pub(crate) reason: RestrictionReason,
    pub(crate) request_id: u64,
    pub(crate) requested_secs: u32,
    pub(crate) consumed_ms: u64,
    pub(crate) applied_wall_ms: u64,
    pub(crate) hard_deadline_wall_ms: u64,
    pub(crate) last_wall_ms: u64,
    pub(crate) last_mono_ms: u64,
    pub(crate) epoch: ClockEpoch,
}

impl Restricted {
    pub fn reason(&self) -> RestrictionReason {
        self.reason
    }
    pub fn request_id(&self) -> u64 {
        self.request_id
    }
    pub fn requested_secs(&self) -> u32 {
        self.requested_secs
    }
    pub fn requested_ms(&self) -> u64 {
        u64::from(self.requested_secs) * 1000
    }
    pub fn consumed_ms(&self) -> u64 {
        self.consumed_ms
    }
    pub fn applied_wall_ms(&self) -> u64 {
        self.applied_wall_ms
    }
    pub fn hard_deadline_wall_ms(&self) -> u64 {
        self.hard_deadline_wall_ms
    }
    pub fn epoch(&self) -> ClockEpoch {
        self.epoch
    }
}

/// Kısıtlama durumu (ekrandan bağımsız; ADR-0016 D-2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestrictionState {
    Free,
    Restricted(Restricted),
}

impl RestrictionState {
    pub fn is_restricted(&self) -> bool {
        matches!(self, RestrictionState::Restricted(_))
    }
}

/// Dışarıya gösterilen anlık görünüm (`GET_RESTRICTION` ve tanılama için).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestrictionSnapshot {
    pub state: SnapshotState,
    /// Son serbest bırakmanın nedeni (bu süreçte).
    pub last_release: Option<ReleaseReason>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnapshotState {
    Free,
    Restricted {
        reason: RestrictionReason,
        request_id: u64,
        requested_secs: u32,
        consumed_ms: u64,
        /// `min(istenen − tüketilen, son tarih − şimdi)`; hiçbir zaman negatif olmaz.
        remaining_ms: u64,
        applied_wall_ms: u64,
        hard_deadline_wall_ms: u64,
    },
}

/// Kaydedilmesi gereken olay (ileride `lifecycle_events`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestrictionEvent {
    Applied {
        reason: RestrictionReason,
        request_id: u64,
        requested_secs: u32,
        hard_deadline_wall_ms: u64,
    },
    Released {
        reason: ReleaseReason,
        consumed_ms: u64,
    },
    ApplyRejected {
        reason: RejectReason,
        request_id: u64,
    },
    /// Kayıtlı kısıtlama yeniden yüklendi ve sürüyor.
    Resumed {
        epoch_changed: bool,
        /// Kapalı kalınan ve kısıtlamadan düşülen süre.
        charged_downtime_ms: u64,
        remaining_ms: u64,
    },
    /// Konsol oturumu değişti; durum değişmez (cihaz düzeyi).
    SessionChanged { from: Option<u32>, to: Option<u32> },
}

impl RestrictionEvent {
    pub fn kind(&self) -> &'static str {
        match self {
            RestrictionEvent::Applied { .. } => "RESTRICTION_APPLIED",
            RestrictionEvent::Released { .. } => "RESTRICTION_RELEASED",
            RestrictionEvent::ApplyRejected { .. } => "RESTRICTION_APPLY_REJECTED",
            RestrictionEvent::Resumed { .. } => "RESTRICTION_RESUMED",
            RestrictionEvent::SessionChanged { .. } => "SURFACE_SESSION_CHANGED",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionOutcome {
    /// `Free → Restricted`.
    Applied,
    /// Aynı istek tekrarlandı; hiçbir şey değişmedi (süre uzamadı).
    AlreadyApplied,
    /// İstek reddedildi; durum değişmedi.
    ApplyRejected(RejectReason),
    /// `Restricted → Free`.
    Released(ReleaseReason),
    /// Serbest bırakma istendi ama kısıtlama yoktu (`Free → Free`).
    NotRestricted,
    /// Kısıtlama sürüyor.
    Continued,
    /// Durum `Free` ve değişmedi.
    Unchanged,
}

/// Bir işlemin sonucu: ne oldu, hangi olaylar kaydedilmeli, kalıcı kayıt
/// yenilenmeli mi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestrictionTransition {
    pub outcome: TransitionOutcome,
    pub events: Vec<RestrictionEvent>,
    /// Durum `Free ↔ Restricted` arasında değişti.
    pub state_changed: bool,
    /// Kalıcı kayıt hemen yazılmalı (uygulama, serbest bırakma, devam).
    pub persist: bool,
}

impl RestrictionTransition {
    pub(crate) fn quiet(outcome: TransitionOutcome) -> Self {
        RestrictionTransition {
            outcome,
            events: Vec::new(),
            state_changed: false,
            persist: false,
        }
    }
}
