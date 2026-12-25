//! Yerel ebeveyn kuralları (P1.C).
//!
//! - Doğrulama ve sürümleme **agent** tarafında yapılır; masaüstü/çocuk
//!   arayüzü kuralları değiştiremez (IPC'de kural yazma komutu yoktur).
//! - Henüz ebeveyn kimlik doğrulaması yok. Bu yüzden tek giriş yolu, agent ile
//!   aynı klasördeki (Program Files → yalnız yönetici yazabilir) **DEV test
//!   dosyasıdır** ([`DEV_POLICY_FILE_NAME`]). Üretim yetkilendirmesi değildir;
//!   üretimde kural değişikliği ebeveyn kimliğiyle yetkilendirilmiş sunucu
//!   kararından gelmelidir (ADR-0002, ADR-0014).
//! - [`BUILTIN_DEFAULT`] yalnız test için önerilen başlangıç değerleridir;
//!   ebeveyn tercihi olarak kaydedilmez.

use crate::calendar::LocalDate;
use crate::schedule::{self, DayRule, ScheduleError, WeekSchedule, DAY_NAMES};
use ipc_protocol::{
    AllowedHours, DayPreview, DayRules, PolicyInfo, PolicyRules, PolicySource, PolicyStatus,
};
use serde::Deserialize;
use std::collections::BTreeMap;

pub const DEV_POLICY_FILE_NAME: &str = "kindora-dev-policy.json";
pub const DEV_POLICY_KIND: &str = "kindora-dev-policy";
/// DEV dosyası için okuma üst sınırı.
pub const MAX_POLICY_FILE_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    pub version: u32,
    pub daily_limit_secs: u32,
    pub break_interval_secs: u32,
    pub break_duration_secs: u32,
    pub first_warning_secs: u32,
    pub final_warning_secs: u32,
    pub idle_threshold_secs: u32,
    /// Güne göre limit ve izinli saatler (P1.F). Kural yoksa [`WeekSchedule::NONE`].
    pub schedule: WeekSchedule,
}

/// Test için önerilen varsayılanlar: 120 dk limit, 30 dk'da bir 5 dk mola,
/// 5 dk ve 1 dk kala uyarı, 5 dk boşta kalma eşiği. Sürüm 0 = dosya yok.
pub const BUILTIN_DEFAULT: Policy = Policy {
    version: 0,
    daily_limit_secs: 120 * 60,
    break_interval_secs: 30 * 60,
    break_duration_secs: 5 * 60,
    first_warning_secs: 5 * 60,
    final_warning_secs: 60,
    idle_threshold_secs: 5 * 60,
    schedule: WeekSchedule::NONE,
};

/// Kabul edilen aralıklar. Alt sınırlar kısa DEV senaryolarına (birkaç dakikalık
/// mola) izin verir; üst sınırlar bozuk değerlerin etkisini sınırlar.
pub mod bounds {
    use std::ops::RangeInclusive;
    pub const VERSION: RangeInclusive<u32> = 1..=1_000_000;
    pub const DAILY_LIMIT: RangeInclusive<u32> = 60..=86_400;
    pub const BREAK_INTERVAL: RangeInclusive<u32> = 60..=14_400;
    pub const BREAK_DURATION: RangeInclusive<u32> = 30..=3_600;
    pub const FIRST_WARNING: RangeInclusive<u32> = 20..=1_800;
    pub const FINAL_WARNING: RangeInclusive<u32> = 10..=600;
    pub const IDLE_THRESHOLD: RangeInclusive<u32> = 30..=3_600;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyError {
    TooLarge,
    Parse(String),
    WrongKind,
    NotMarkedDev,
    OutOfRange(&'static str),
    WarningOrder,
    Schedule(ScheduleError),
}

impl std::fmt::Display for PolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PolicyError::TooLarge => write!(f, "policy file too large"),
            PolicyError::Parse(e) => write!(f, "parse error: {e}"),
            PolicyError::WrongKind => write!(f, "kind must be {DEV_POLICY_KIND}"),
            PolicyError::NotMarkedDev => write!(f, "dev_only must be true"),
            PolicyError::OutOfRange(field) => write!(f, "{field} out of range"),
            PolicyError::Schedule(e) => write!(f, "schedule: {e}"),
            PolicyError::WarningOrder => {
                write!(
                    f,
                    "required: final_warning < first_warning < break_interval"
                )
            }
        }
    }
}

impl PolicyError {
    /// Kısa, sabit tanılama kodu (arayüz ve denetim kaydı için).
    pub fn code(&self) -> String {
        match self {
            PolicyError::TooLarge => "too_large".into(),
            PolicyError::Parse(_) => "parse_error".into(),
            PolicyError::WrongKind => "wrong_kind".into(),
            PolicyError::NotMarkedDev => "not_marked_dev".into(),
            PolicyError::OutOfRange(field) => {
                format!("{}_out_of_range", field.replace('.', "_"))
            }
            PolicyError::WarningOrder => "warning_order".into(),
            PolicyError::Schedule(e) => match e {
                ScheduleError::TooManyWindows => "too_many_windows".into(),
                ScheduleError::BadWindow => "bad_window".into(),
                ScheduleError::Overlap => "windows_overlap".into(),
                ScheduleError::BadTime => "bad_time".into(),
                ScheduleError::UnknownDay => "unknown_day".into(),
            },
        }
    }
}

fn hhmm(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

fn ranges(w: &schedule::Windows) -> Vec<[String; 2]> {
    w.as_slice()
        .iter()
        .map(|(a, b)| [hhmm(*a), hhmm(*b)])
        .collect()
}

impl Policy {
    /// Kural belgesinden politika (P2.A). `version` çağıranın verdiği sürümdür
    /// (yönetilen politikada `revision`). DEV dosyasıyla **aynı** doğrulama.
    pub fn from_rules(version: u32, r: &PolicyRules) -> Result<Policy, PolicyError> {
        let hours = r.allowed_hours.as_ref().map(|h| AllowedHoursFile {
            weekday: h.weekday.clone(),
            weekend: h.weekend.clone(),
        });
        let days: Option<BTreeMap<String, DayFile>> = r.schedule.as_ref().map(|m| {
            m.iter()
                .map(|(k, d)| {
                    (
                        k.clone(),
                        DayFile {
                            limit_secs: d.limit_secs,
                            allowed_hours: d.allowed_hours.clone(),
                        },
                    )
                })
                .collect()
        });
        let p = Policy {
            version,
            daily_limit_secs: r.daily_limit_secs,
            break_interval_secs: r.break_interval_secs,
            break_duration_secs: r.break_duration_secs,
            first_warning_secs: r.first_warning_secs,
            final_warning_secs: r.final_warning_secs,
            idle_threshold_secs: r.idle_threshold_secs,
            schedule: build_schedule(
                r.weekday_limit_secs,
                r.weekend_limit_secs,
                hours.as_ref(),
                days.as_ref(),
            )
            .map_err(PolicyError::Schedule)?,
        };
        p.validate()?;
        Ok(p)
    }

    /// Politikanın normalleştirilmiş kural belgesi. Hafta içi (5 gün) ya da
    /// hafta sonu (2 gün) aynıysa grup kuralı, değilse gün kuralı yazılır.
    /// `from_rules(v, &p.to_rules())` aynı çizelgeyi verir.
    pub fn to_rules(&self) -> PolicyRules {
        let d = &self.schedule.days;
        let common = |range: std::ops::Range<usize>| -> (Option<u32>, Option<schedule::Windows>, bool, bool) {
            let first = d[range.start];
            let same_limit = d[range.clone()].iter().all(|x| x.limit_secs == first.limit_secs);
            let same_windows = d[range].iter().all(|x| x.windows == first.windows);
            (
                if same_limit { first.limit_secs } else { None },
                if same_windows { first.windows } else { None },
                same_limit,
                same_windows,
            )
        };
        let (wd_limit, wd_windows, wd_same_limit, wd_same_windows) = common(0..5);
        let (we_limit, we_windows, we_same_limit, we_same_windows) = common(5..7);
        let mut days: BTreeMap<String, DayRules> = BTreeMap::new();
        for (i, rule) in d.iter().enumerate() {
            let (same_limit, same_windows) = if i < 5 {
                (wd_same_limit, wd_same_windows)
            } else {
                (we_same_limit, we_same_windows)
            };
            let day = DayRules {
                limit_secs: if same_limit { None } else { rule.limit_secs },
                allowed_hours: if same_windows {
                    None
                } else {
                    rule.windows.as_ref().map(ranges)
                },
            };
            if day != DayRules::default() {
                days.insert(DAY_NAMES[i].to_owned(), day);
            }
        }
        let allowed_hours = AllowedHours {
            weekday: wd_windows.as_ref().map(ranges),
            weekend: we_windows.as_ref().map(ranges),
        };
        PolicyRules {
            daily_limit_secs: self.daily_limit_secs,
            weekday_limit_secs: wd_limit,
            weekend_limit_secs: we_limit,
            allowed_hours: (allowed_hours != AllowedHours::default()).then_some(allowed_hours),
            schedule: (!days.is_empty()).then_some(days),
            break_interval_secs: self.break_interval_secs,
            break_duration_secs: self.break_duration_secs,
            first_warning_secs: self.first_warning_secs,
            final_warning_secs: self.final_warning_secs,
            idle_threshold_secs: self.idle_threshold_secs,
        }
    }

    /// Pazartesi … Pazar için yürürlükteki limit ve izinli saatler.
    pub fn week_preview(&self) -> Vec<DayPreview> {
        self.schedule
            .days
            .iter()
            .map(|d| DayPreview {
                limit_secs: d.limit_secs.unwrap_or(self.daily_limit_secs),
                windows: d
                    .windows
                    .map(|w| w.as_slice().iter().map(|(a, b)| [*a, *b]).collect()),
            })
            .collect()
    }

    pub fn validate(&self) -> Result<(), PolicyError> {
        let check = |v: u32, r: std::ops::RangeInclusive<u32>, name| {
            if r.contains(&v) {
                Ok(())
            } else {
                Err(PolicyError::OutOfRange(name))
            }
        };
        check(self.version, bounds::VERSION, "version")?;
        check(
            self.daily_limit_secs,
            bounds::DAILY_LIMIT,
            "daily_limit_secs",
        )?;
        check(
            self.break_interval_secs,
            bounds::BREAK_INTERVAL,
            "break_interval_secs",
        )?;
        check(
            self.break_duration_secs,
            bounds::BREAK_DURATION,
            "break_duration_secs",
        )?;
        check(
            self.first_warning_secs,
            bounds::FIRST_WARNING,
            "first_warning_secs",
        )?;
        check(
            self.final_warning_secs,
            bounds::FINAL_WARNING,
            "final_warning_secs",
        )?;
        check(
            self.idle_threshold_secs,
            bounds::IDLE_THRESHOLD,
            "idle_threshold_secs",
        )?;
        if !(self.final_warning_secs < self.first_warning_secs
            && self.first_warning_secs < self.break_interval_secs)
        {
            return Err(PolicyError::WarningOrder);
        }
        for d in &self.schedule.days {
            if let Some(l) = d.limit_secs {
                check(l, bounds::DAILY_LIMIT, "schedule.limit_secs")?;
            }
        }
        Ok(())
    }

    /// `day` için geçerli günlük limit (saniye).
    pub fn limit_secs_for(&self, day: LocalDate) -> u32 {
        self.schedule
            .rule_for(day)
            .limit_secs
            .unwrap_or(self.daily_limit_secs)
    }

    pub fn limit_ms_for(&self, day: LocalDate) -> u64 {
        u64::from(self.limit_secs_for(day)) * 1000
    }

    /// [`Self::canonical_json`] çıktısını okur. Geçersiz kayıt `None`.
    pub fn from_canonical_json(json: &str) -> Option<Policy> {
        let c: CanonicalPolicy = serde_json::from_str(json).ok()?;
        let mut schedule = WeekSchedule::NONE;
        if let Some(days) = c.schedule {
            for (i, d) in days.iter().enumerate() {
                schedule.days[i] = DayRule {
                    limit_secs: d.limit_secs,
                    windows: match &d.windows {
                        None => None,
                        Some(w) => {
                            let pairs: Vec<(u16, u16)> = w.iter().map(|p| (p[0], p[1])).collect();
                            Some(schedule::Windows::new(&pairs).ok()?)
                        }
                    },
                };
            }
        }
        let p = Policy {
            version: c.version,
            daily_limit_secs: c.daily_limit_secs,
            break_interval_secs: c.break_interval_secs,
            break_duration_secs: c.break_duration_secs,
            first_warning_secs: c.first_warning_secs,
            final_warning_secs: c.final_warning_secs,
            idle_threshold_secs: c.idle_threshold_secs,
            schedule,
        };
        p.validate().ok()?;
        Some(p)
    }

    /// Karşılaştırma ve saklama için kanonik JSON (alan sırası sabit).
    ///
    /// Çizelgesi olmayan politika P1.C biçimiyle **aynı** yazılır; böylece
    /// eski agent ikilisi kaydı okumayı sürdürür. Çizelgeli kaydı eski ikili
    /// okuyamaz ve yok sayar (yerleşik varsayılana düşer; kısıtlama yoktur).
    pub fn canonical_json(&self) -> String {
        let schedule = if self.schedule.is_none() {
            String::new()
        } else {
            format!(",\"schedule\":{}", self.schedule.canonical_json())
        };
        format!(
            "{{\"version\":{},\"daily_limit_secs\":{},\"break_interval_secs\":{},\"break_duration_secs\":{},\"first_warning_secs\":{},\"final_warning_secs\":{},\"idle_threshold_secs\":{}{schedule}}}",
            self.version,
            self.daily_limit_secs,
            self.break_interval_secs,
            self.break_duration_secs,
            self.first_warning_secs,
            self.final_warning_secs,
            self.idle_threshold_secs
        )
    }

    pub fn info(&self, source: PolicySource, status: PolicyStatus) -> PolicyInfo {
        PolicyInfo {
            version: self.version,
            source,
            status,
            daily_limit_secs: self.daily_limit_secs,
            break_interval_secs: self.break_interval_secs,
            break_duration_secs: self.break_duration_secs,
            first_warning_secs: self.first_warning_secs,
            final_warning_secs: self.final_warning_secs,
            idle_threshold_secs: self.idle_threshold_secs,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CanonicalDay {
    limit_secs: Option<u32>,
    windows: Option<Vec<[u16; 2]>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CanonicalPolicy {
    version: u32,
    daily_limit_secs: u32,
    break_interval_secs: u32,
    break_duration_secs: u32,
    first_warning_secs: u32,
    final_warning_secs: u32,
    idle_threshold_secs: u32,
    #[serde(default)]
    schedule: Option<[CanonicalDay; 7]>,
}

/// Hafta içi / hafta sonu izinli saatleri (`HH:MM` çiftleri).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowedHoursFile {
    #[serde(default)]
    weekday: Option<Vec<[String; 2]>>,
    #[serde(default)]
    weekend: Option<Vec<[String; 2]>>,
}

/// Tek bir günün çizelge kuralı; verilen alan genel kuralın yerine geçer.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DayFile {
    #[serde(default)]
    limit_secs: Option<u32>,
    #[serde(default)]
    allowed_hours: Option<Vec<[String; 2]>>,
}

/// Dosyadaki isteğe bağlı kuralları 7 günlük çizelgeye indirger.
/// Öncelik: `schedule.<gün>` → `weekday_*` / `weekend_*` → genel limit.
fn build_schedule(
    weekday_limit: Option<u32>,
    weekend_limit: Option<u32>,
    hours: Option<&AllowedHoursFile>,
    days: Option<&BTreeMap<String, DayFile>>,
) -> Result<WeekSchedule, ScheduleError> {
    let mut out = WeekSchedule::NONE;
    let weekday_windows = match hours.and_then(|h| h.weekday.as_ref()) {
        Some(w) => Some(schedule::parse_windows(w)?),
        None => None,
    };
    let weekend_windows = match hours.and_then(|h| h.weekend.as_ref()) {
        Some(w) => Some(schedule::parse_windows(w)?),
        None => None,
    };
    for (i, rule) in out.days.iter_mut().enumerate() {
        let weekend = i >= 5;
        rule.limit_secs = if weekend {
            weekend_limit
        } else {
            weekday_limit
        };
        rule.windows = if weekend {
            weekend_windows
        } else {
            weekday_windows
        };
    }
    if let Some(days) = days {
        for (name, d) in days {
            let i = DAY_NAMES
                .iter()
                .position(|n| n == name)
                .ok_or(ScheduleError::UnknownDay)?;
            if let Some(l) = d.limit_secs {
                out.days[i].limit_secs = Some(l);
            }
            if let Some(w) = &d.allowed_hours {
                out.days[i].windows = Some(schedule::parse_windows(w)?);
            }
        }
    }
    Ok(out)
}

/// DEV test dosyasının biçimi. Bilinmeyen alan reddedilir; `kind` ve
/// `dev_only: true` dosyanın test amaçlı olduğunu açıkça belirtir.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DevPolicyFile {
    kind: String,
    dev_only: bool,
    version: u32,
    daily_limit_secs: u32,
    break_interval_secs: u32,
    break_duration_secs: u32,
    first_warning_secs: u32,
    final_warning_secs: u32,
    idle_threshold_secs: u32,
    /// P1.F — isteğe bağlı kurallar; hiçbiri yoksa dosya P1.C biçimidir.
    #[serde(default)]
    weekday_limit_secs: Option<u32>,
    #[serde(default)]
    weekend_limit_secs: Option<u32>,
    #[serde(default)]
    allowed_hours: Option<AllowedHoursFile>,
    /// Gün adları: `mon`, `tue`, `wed`, `thu`, `fri`, `sat`, `sun`.
    #[serde(default)]
    schedule: Option<BTreeMap<String, DayFile>>,
    /// Serbest açıklama (ör. "Lenovo hızlı mola testi"); yorumlanmaz.
    #[serde(default)]
    #[allow(dead_code)]
    note: Option<String>,
}

pub fn parse_dev_policy(bytes: &[u8]) -> Result<Policy, PolicyError> {
    if bytes.len() > MAX_POLICY_FILE_BYTES {
        return Err(PolicyError::TooLarge);
    }
    // Windows not defteri UTF-8 BOM ekleyebilir.
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let f: DevPolicyFile =
        serde_json::from_slice(bytes).map_err(|e| PolicyError::Parse(e.to_string()))?;
    if f.kind != DEV_POLICY_KIND {
        return Err(PolicyError::WrongKind);
    }
    if !f.dev_only {
        return Err(PolicyError::NotMarkedDev);
    }
    let p = Policy {
        version: f.version,
        daily_limit_secs: f.daily_limit_secs,
        break_interval_secs: f.break_interval_secs,
        break_duration_secs: f.break_duration_secs,
        first_warning_secs: f.first_warning_secs,
        final_warning_secs: f.final_warning_secs,
        idle_threshold_secs: f.idle_threshold_secs,
        schedule: build_schedule(
            f.weekday_limit_secs,
            f.weekend_limit_secs,
            f.allowed_hours.as_ref(),
            f.schedule.as_ref(),
        )
        .map_err(PolicyError::Schedule)?,
    };
    p.validate()?;
    Ok(p)
}

/// SQLite'ta saklanan son geçerli politika.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredPolicy {
    pub policy: Policy,
    pub source: PolicySource,
}

/// DEV dosyasının bu denetimdeki hâli.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DevFileRead {
    Missing,
    Unreadable(String),
    Content(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolution {
    pub active: Policy,
    pub info: PolicyInfo,
    /// `Some`: bu politika yeni son geçerli politika olarak saklanmalı.
    pub store: Option<StoredPolicy>,
    /// Kayda geçecek açıklama (ör. hata nedeni); yalnız durum değişince yazılır.
    pub detail: Option<String>,
}

/// Politika seçimi (saf işlev).
///
/// - Dosya yok → yerleşik test varsayılanları.
/// - Dosya geçerli ve sürümü son geçerliden büyük → uygulanır ve saklanır.
/// - Dosya geçerli ama sürümü düşük/eşit ve içerik farklı → geri alma reddedilir,
///   son geçerli kullanılır.
/// - Dosya bozuk → son geçerli (yoksa varsayılan). Bozuk politika cihazı
///   kilitlemez; bu sürümde hiçbir kısıtlama zaten uygulanmaz.
pub fn resolve(read: &DevFileRead, stored: Option<&StoredPolicy>) -> Resolution {
    let fallback = |status: PolicyStatus, detail: String| match stored {
        Some(s) => Resolution {
            active: s.policy,
            info: s.policy.info(s.source, status),
            store: None,
            detail: Some(detail),
        },
        None => Resolution {
            active: BUILTIN_DEFAULT,
            info: BUILTIN_DEFAULT.info(PolicySource::BuiltinDefault, status),
            store: None,
            detail: Some(detail),
        },
    };
    match read {
        DevFileRead::Missing => Resolution {
            active: BUILTIN_DEFAULT,
            info: BUILTIN_DEFAULT.info(PolicySource::BuiltinDefault, PolicyStatus::Ok),
            store: None,
            detail: None,
        },
        DevFileRead::Unreadable(e) => {
            let status = if stored.is_some() {
                PolicyStatus::InvalidKeptLast
            } else {
                PolicyStatus::InvalidUsingDefault
            };
            fallback(status, format!("unreadable: {e}"))
        }
        DevFileRead::Content(bytes) => match parse_dev_policy(bytes) {
            Err(e) => {
                let status = if stored.is_some() {
                    PolicyStatus::InvalidKeptLast
                } else {
                    PolicyStatus::InvalidUsingDefault
                };
                fallback(status, e.to_string())
            }
            Ok(p) => match stored {
                Some(s) if s.policy == p => Resolution {
                    active: p,
                    info: p.info(PolicySource::DevFile, PolicyStatus::Ok),
                    store: None,
                    detail: None,
                },
                Some(s) if p.version <= s.policy.version => fallback(
                    PolicyStatus::VersionRejected,
                    format!(
                        "version {} not newer than last valid {}",
                        p.version, s.policy.version
                    ),
                ),
                _ => Resolution {
                    active: p,
                    info: p.info(PolicySource::DevFile, PolicyStatus::Ok),
                    store: Some(StoredPolicy {
                        policy: p,
                        source: PolicySource::DevFile,
                    }),
                    detail: Some(format!("applied version {}", p.version)),
                },
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(version: u32, interval: u32) -> Vec<u8> {
        format!(
            r#"{{"kind":"kindora-dev-policy","dev_only":true,"version":{version},
               "daily_limit_secs":600,"break_interval_secs":{interval},"break_duration_secs":60,
               "first_warning_secs":60,"final_warning_secs":20,"idle_threshold_secs":60,
               "note":"hızlı test"}}"#
        )
        .into_bytes()
    }

    #[test]
    fn builtin_defaults_match_requested_test_values_and_validate() {
        assert_eq!(BUILTIN_DEFAULT.daily_limit_secs, 7200);
        assert_eq!(BUILTIN_DEFAULT.break_interval_secs, 1800);
        assert_eq!(BUILTIN_DEFAULT.break_duration_secs, 300);
        assert_eq!(BUILTIN_DEFAULT.first_warning_secs, 300);
        assert_eq!(BUILTIN_DEFAULT.final_warning_secs, 60);
        assert_eq!(BUILTIN_DEFAULT.idle_threshold_secs, 300);
        // Sürüm 0 dosyada geçersizdir; varsayılan "dosya yok" anlamına gelir.
        assert_eq!(
            BUILTIN_DEFAULT.validate(),
            Err(PolicyError::OutOfRange("version"))
        );
        assert!(Policy {
            version: 1,
            ..BUILTIN_DEFAULT
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn dev_file_parses_with_bom_and_rejects_bad_input() {
        let mut with_bom = b"\xEF\xBB\xBF".to_vec();
        with_bom.extend(file(2, 180));
        assert_eq!(parse_dev_policy(&with_bom).unwrap().version, 2);

        let bad: Vec<(Vec<u8>, &str)> = vec![
            (b"{".to_vec(), "parse"),
            (
                file(2, 180)
                    .iter()
                    .copied()
                    .chain(b" ".repeat(5000))
                    .collect(),
                "large",
            ),
            (
                String::from_utf8(file(2, 180))
                    .unwrap()
                    .replace("kindora-dev-policy", "prod")
                    .into_bytes(),
                "kind",
            ),
            (
                String::from_utf8(file(2, 180))
                    .unwrap()
                    .replace("true", "false")
                    .into_bytes(),
                "dev_only",
            ),
            (
                String::from_utf8(file(2, 180))
                    .unwrap()
                    .replace("\"note\"", "\"lock\":true,\"note\"")
                    .into_bytes(),
                "unknown field",
            ),
            (file(2, 50), "interval below range"),
            (file(2, 60), "first warning == interval"),
            (file(0, 180), "version 0"),
            (
                String::from_utf8(file(2, 180))
                    .unwrap()
                    .replace("\"final_warning_secs\":20", "\"final_warning_secs\":60")
                    .into_bytes(),
                "final == first",
            ),
            (
                String::from_utf8(file(2, 180))
                    .unwrap()
                    .replace("600", "-5")
                    .into_bytes(),
                "negative",
            ),
        ];
        for (b, why) in bad {
            assert!(parse_dev_policy(&b).is_err(), "{why}");
        }
    }

    #[test]
    fn resolution_rules() {
        // Dosya yok → varsayılan, saklanmaz.
        let r = resolve(&DevFileRead::Missing, None);
        assert_eq!(r.info.source, PolicySource::BuiltinDefault);
        assert_eq!(r.active, BUILTIN_DEFAULT);
        assert!(r.store.is_none());

        // Bozuk ve önceki yok → varsayılan, durum açık.
        let r = resolve(&DevFileRead::Content(b"nope".to_vec()), None);
        assert_eq!(r.info.status, PolicyStatus::InvalidUsingDefault);
        assert_eq!(r.active, BUILTIN_DEFAULT);

        // Geçerli → uygulanır ve saklanır.
        let r = resolve(&DevFileRead::Content(file(3, 180)), None);
        assert_eq!(r.info.status, PolicyStatus::Ok);
        assert_eq!(r.info.source, PolicySource::DevFile);
        let stored = r.store.clone().unwrap();

        // Aynı içerik → yeniden saklanmaz.
        let r = resolve(&DevFileRead::Content(file(3, 180)), Some(&stored));
        assert!(r.store.is_none());
        assert_eq!(r.info.status, PolicyStatus::Ok);

        // Bozuk → son geçerli korunur.
        let r = resolve(&DevFileRead::Content(b"{}".to_vec()), Some(&stored));
        assert_eq!(r.info.status, PolicyStatus::InvalidKeptLast);
        assert_eq!(r.active, stored.policy);
        let r = resolve(&DevFileRead::Unreadable("denied".into()), Some(&stored));
        assert_eq!(r.info.status, PolicyStatus::InvalidKeptLast);

        // Eski veya aynı sürümde farklı içerik → reddedilir.
        for f in [file(2, 240), file(3, 240)] {
            let r = resolve(&DevFileRead::Content(f), Some(&stored));
            assert_eq!(r.info.status, PolicyStatus::VersionRejected);
            assert_eq!(r.active, stored.policy);
            assert!(r.store.is_none());
        }

        // Yeni sürüm → uygulanır.
        let r = resolve(&DevFileRead::Content(file(4, 240)), Some(&stored));
        assert_eq!(r.active.break_interval_secs, 240);
        assert!(r.store.is_some());

        // Dosya kaldırılınca varsayılana döner (DEV dosyası üretim varsayılanını değiştirmez).
        let r = resolve(&DevFileRead::Missing, Some(&stored));
        assert_eq!(r.active, BUILTIN_DEFAULT);
    }

    fn with(extra: &str) -> Vec<u8> {
        format!(
            r#"{{"kind":"kindora-dev-policy","dev_only":true,"version":7,
               "daily_limit_secs":7200,"break_interval_secs":1800,"break_duration_secs":300,
               "first_warning_secs":300,"final_warning_secs":60,"idle_threshold_secs":300{extra}}}"#
        )
        .into_bytes()
    }

    #[test]
    fn a_file_without_the_new_rules_is_the_p1c_policy_and_keeps_its_stored_form() {
        let p = parse_dev_policy(&with("")).unwrap();
        assert!(p.schedule.is_none());
        // P1.C ikilisinin yazdığı ve okuduğu kayıtla bayt bayt aynı.
        assert_eq!(
            p.canonical_json(),
            "{\"version\":7,\"daily_limit_secs\":7200,\"break_interval_secs\":1800,\"break_duration_secs\":300,\"first_warning_secs\":300,\"final_warning_secs\":60,\"idle_threshold_secs\":300}"
        );
        assert_eq!(Policy::from_canonical_json(&p.canonical_json()), Some(p));
    }

    #[test]
    fn schedule_rules_parse_and_round_trip_through_the_stored_form() {
        let p = parse_dev_policy(&with(
            r#","weekday_limit_secs":3600,"weekend_limit_secs":10800,
               "allowed_hours":{"weekday":[["07:00","08:00"],["16:00","20:30"]],"weekend":[["09:00","24:00"]]},
               "schedule":{"wed":{"limit_secs":1800},"sun":{"allowed_hours":[]}}"#,
        ))
        .unwrap();
        assert_eq!(p.schedule.days[0].limit_secs, Some(3600));
        assert_eq!(p.schedule.days[2].limit_secs, Some(1800));
        assert_eq!(p.schedule.days[5].limit_secs, Some(10_800));
        assert_eq!(
            p.schedule.days[2].windows.unwrap().as_slice(),
            &[(420, 480), (960, 1230)]
        );
        assert_eq!(
            p.schedule.days[5].windows.unwrap().as_slice(),
            &[(540, 1440)]
        );
        assert_eq!(p.schedule.days[6].windows.unwrap().as_slice(), &[]);
        let json = p.canonical_json();
        assert!(json.contains("\"schedule\":["), "{json}");
        assert_eq!(Policy::from_canonical_json(&json), Some(p));
        assert!(json.len() < 1024, "{}", json.len());

        // En büyük çizelge de dosya ve kayıt sınırlarının içinde kalır.
        let day = r#"{"limit_secs":86400,"allowed_hours":[["00:00","05:59"],["06:00","11:59"],["12:00","17:59"],["18:00","24:00"]]}"#;
        let all: Vec<String> = crate::schedule::DAY_NAMES
            .iter()
            .map(|n| format!("\"{n}\":{day}"))
            .collect();
        let big = with(&format!(",\"schedule\":{{{}}}", all.join(",")));
        assert!(big.len() < MAX_POLICY_FILE_BYTES, "{}", big.len());
        let p = parse_dev_policy(&big).unwrap();
        assert_eq!(Policy::from_canonical_json(&p.canonical_json()), Some(p));
    }

    #[test]
    fn invalid_schedule_rules_reject_the_whole_file() {
        let bad = [
            (r#","weekday_limit_secs":59"#, "limit below range"),
            (r#","weekend_limit_secs":86401"#, "limit above range"),
            (r#","schedule":{"mon":{"limit_secs":0}}"#, "zero limit"),
            (
                r#","schedule":{"monday":{"limit_secs":3600}}"#,
                "unknown day",
            ),
            (r#","schedule":{"mon":{"limit":3600}}"#, "unknown field"),
            (
                r#","allowed_hours":{"weekday":[["20:00","16:00"]]}"#,
                "reversed",
            ),
            (
                r#","allowed_hours":{"weekday":[["16:00","16:00"]]}"#,
                "empty window",
            ),
            (
                r#","allowed_hours":{"weekday":[["16:00","18:00"],["17:00","19:00"]]}"#,
                "overlap",
            ),
            (
                r#","allowed_hours":{"weekday":[["16:00","18:00"],["07:00","08:00"]]}"#,
                "unsorted",
            ),
            (
                r#","allowed_hours":{"weekday":[["16:00","24:01"]]}"#,
                "past midnight",
            ),
            (
                r#","allowed_hours":{"weekday":[["4pm","8pm"]]}"#,
                "bad time",
            ),
            (
                r#","allowed_hours":{"weekday":[["16:00"]]}"#,
                "single value",
            ),
            (
                r#","allowed_hours":{"holiday":[["16:00","20:00"]]}"#,
                "unknown group",
            ),
            (
                r#","allowed_hours":{"weekday":[["00:00","01:00"],["02:00","03:00"],["04:00","05:00"],["06:00","07:00"],["08:00","09:00"]]}"#,
                "too many windows",
            ),
            (r#","lock_screen":true"#, "unknown top-level field"),
        ];
        for (extra, why) in bad {
            assert!(parse_dev_policy(&with(extra)).is_err(), "{why}");
        }
        // Bozuk çizelge son geçerli politikayı değiştirmez, kısıtlama da getirmez.
        let stored = StoredPolicy {
            policy: parse_dev_policy(&with("")).unwrap(),
            source: PolicySource::DevFile,
        };
        let r = resolve(
            &DevFileRead::Content(with(r#","weekday_limit_secs":59"#)),
            Some(&stored),
        );
        assert_eq!(r.info.status, PolicyStatus::InvalidKeptLast);
        assert_eq!(r.active, stored.policy);
    }

    #[test]
    fn stored_form_rejects_tampered_or_unknown_content() {
        for bad in [
            "",
            "{}",
            "{\"version\":1}",
            // Bilinmeyen alan (ör. gelecekteki bir sürümün kaydı).
            "{\"version\":7,\"daily_limit_secs\":7200,\"break_interval_secs\":1800,\"break_duration_secs\":300,\"first_warning_secs\":300,\"final_warning_secs\":60,\"idle_threshold_secs\":300,\"lock\":true}",
            // 6 günlük çizelge.
            "{\"version\":7,\"daily_limit_secs\":7200,\"break_interval_secs\":1800,\"break_duration_secs\":300,\"first_warning_secs\":300,\"final_warning_secs\":60,\"idle_threshold_secs\":300,\"schedule\":[]}",
        ] {
            assert_eq!(Policy::from_canonical_json(bad), None, "{bad}");
        }
        let seven = |day: &str| {
            let days = [day; 7].join(",");
            format!("{{\"version\":7,\"daily_limit_secs\":7200,\"break_interval_secs\":1800,\"break_duration_secs\":300,\"first_warning_secs\":300,\"final_warning_secs\":60,\"idle_threshold_secs\":300,\"schedule\":[{days}]}}")
        };
        assert!(Policy::from_canonical_json(&seven(
            "{\"limit_secs\":null,\"windows\":[[60,120]]}"
        ))
        .is_some());
        for day in [
            "{\"limit_secs\":10,\"windows\":null}",
            "{\"limit_secs\":null,\"windows\":[[120,60]]}",
            "{\"limit_secs\":null,\"windows\":[[0,1441]]}",
            "{\"limit_secs\":null,\"windows\":[[0,1],[2,3],[4,5],[6,7],[8,9]]}",
        ] {
            assert_eq!(Policy::from_canonical_json(&seven(day)), None, "{day}");
        }
    }

    #[test]
    fn a_schedule_change_needs_a_newer_version_like_any_other_change() {
        let first = resolve(&DevFileRead::Content(with("")), None);
        let stored = first.store.unwrap();
        let r = resolve(
            &DevFileRead::Content(with(r#","weekday_limit_secs":3600"#)),
            Some(&stored),
        );
        assert_eq!(r.info.status, PolicyStatus::VersionRejected);
        assert!(r.active.schedule.is_none());
        let newer = String::from_utf8(with(r#","weekday_limit_secs":3600"#))
            .unwrap()
            .replace("\"version\":7", "\"version\":8");
        let r = resolve(&DevFileRead::Content(newer.into_bytes()), Some(&stored));
        assert_eq!(r.info.status, PolicyStatus::Ok);
        assert_eq!(r.active.schedule.days[0].limit_secs, Some(3600));
        assert!(r.store.is_some());
    }

    #[test]
    fn rules_documents_round_trip_and_share_the_dev_file_validation() {
        let files = [
            "",
            r#","weekday_limit_secs":7200,"weekend_limit_secs":10800"#,
            r#","allowed_hours":{"weekday":[["16:00","20:00"]],"weekend":[["10:00","21:00"]]}"#,
            r#","weekday_limit_secs":3600,"schedule":{"wed":{"limit_secs":1800},"sun":{"allowed_hours":[]}}"#,
            r#","schedule":{"mon":{"limit_secs":60,"allowed_hours":[["00:00","24:00"]]},"sat":{"limit_secs":86400}}"#,
            r#","allowed_hours":{"weekday":[["07:00","08:00"],["16:00","20:00"]]},"schedule":{"fri":{"allowed_hours":[["16:00","22:00"]]}}"#,
        ];
        for extra in files {
            let p = parse_dev_policy(&with(extra)).unwrap();
            let rules = p.to_rules();
            let back = Policy::from_rules(p.version, &rules).unwrap();
            assert_eq!(back, p, "{extra}");
            // Normalleştirme kararlıdır ve tel biçiminden geri okunur.
            assert_eq!(back.to_rules(), rules);
            let json = serde_json::to_string(&rules).unwrap();
            assert!(json.len() < 1500, "{}", json.len());
            assert_eq!(serde_json::from_str::<PolicyRules>(&json).unwrap(), rules);
            assert_eq!(p.week_preview().len(), 7);
        }
        // Beş gün aynıysa grup kuralı yazılır; gün kuralı yalnız fark için.
        let p = parse_dev_policy(&with(
            r#","schedule":{"mon":{"limit_secs":3600},"tue":{"limit_secs":3600},"wed":{"limit_secs":3600},"thu":{"limit_secs":3600},"fri":{"limit_secs":3600}}"#,
        ))
        .unwrap();
        let rules = p.to_rules();
        assert_eq!(rules.weekday_limit_secs, Some(3600));
        assert_eq!(rules.schedule, None);
        let week = p.week_preview();
        assert_eq!((week[0].limit_secs, week[5].limit_secs), (3600, 7200));

        // Aynı sınırlar ve aynı hata kodları.
        let mut bad = p.to_rules();
        bad.weekday_limit_secs = Some(59);
        let e = Policy::from_rules(1, &bad).unwrap_err();
        assert_eq!(e.code(), "schedule_limit_secs_out_of_range");
        let mut bad = p.to_rules();
        bad.break_interval_secs = 30;
        assert_eq!(
            Policy::from_rules(1, &bad).unwrap_err().code(),
            "break_interval_secs_out_of_range"
        );
        let mut bad = p.to_rules();
        bad.allowed_hours = Some(AllowedHours {
            weekday: Some(vec![["20:00".into(), "16:00".into()]]),
            weekend: None,
        });
        assert_eq!(
            Policy::from_rules(1, &bad).unwrap_err().code(),
            "bad_window"
        );
        assert_eq!(
            Policy::from_rules(0, &p.to_rules()).unwrap_err().code(),
            "version_out_of_range"
        );
        assert!(serde_json::from_str::<PolicyRules>(
            r#"{"daily_limit_secs":7200,"break_interval_secs":1800,"break_duration_secs":300,"first_warning_secs":300,"final_warning_secs":60,"idle_threshold_secs":300,"lock":true}"#
        )
        .is_err());
    }
}
