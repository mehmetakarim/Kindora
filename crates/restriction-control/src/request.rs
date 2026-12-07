//! DEV denetim dosyasının katı ayrıştırılması (saf; platformdan bağımsız).
//!
//! Dosya güvenilmeyen girdidir. Kurallar:
//! - boyut sınırı ([`MAX_CONTROL_FILE_BYTES`]), geçerli UTF-8 (BOM kabul edilir);
//! - tek bir JSON nesnesi; **yinelenen anahtar reddedilir** (hangi değerin
//!   geçerli olduğu belirsiz kalmasın);
//! - bilinmeyen alan, eksik zorunlu alan ve yanlış tür reddedilir;
//! - sürüm, işlem ve süre sınırları denetlenir; süre asla kısaltılarak kabul
//!   edilmez.
//!
//! Dosyada gizli anahtar, parola veya çocuğa ait veri alanı **yoktur**.

use restriction::{ApplyRequest, RestrictionReason, DEFAULT_DURATION_SECS, MAX_DURATION_SECS};
use serde::de::{MapAccess, Visitor};
use serde::Deserializer;
use serde_json::Value;

/// Dosya adı; yalnız agent'ın kurulum klasöründen kabul edilir.
pub const CONTROL_FILE_NAME: &str = "kindora-dev-restriction.json";
/// `kind` alanının tek geçerli değeri (başka Kindora dosyalarıyla karışmasın).
pub const CONTROL_KIND: &str = "kindora-dev-restriction";
/// Dosya biçim sürümü.
pub const CONTROL_FORMAT_VERSION: u64 = 1;
/// Dosya boyutu üst sınırı.
pub const MAX_CONTROL_FILE_BYTES: usize = 1024;

/// Doğrulanmış denetim isteği.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlRequest {
    Apply {
        request_id: u64,
        /// Doğrulanmış süre: `1..=1800`. Dosyada yoksa 600.
        duration_secs: u32,
    },
    Release {
        request_id: u64,
    },
}

impl ControlRequest {
    pub fn request_id(&self) -> u64 {
        match self {
            ControlRequest::Apply { request_id, .. } | ControlRequest::Release { request_id } => {
                *request_id
            }
        }
    }

    /// Durum makinesine verilecek istek (`apply` için).
    pub fn to_apply_request(&self) -> Option<ApplyRequest> {
        match self {
            ControlRequest::Apply {
                request_id,
                duration_secs,
            } => Some(ApplyRequest {
                reason: RestrictionReason::DevFile,
                request_id: *request_id,
                duration_secs: Some(i64::from(*duration_secs)),
            }),
            ControlRequest::Release { .. } => None,
        }
    }
}

/// Ayrıştırma hatası. Her değerin sabit bir [`ControlError::code`] metni vardır.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlError {
    TooLarge {
        bytes: usize,
    },
    Empty,
    InvalidUtf8,
    /// Sözdizimi hatası, nesne olmayan kök veya nesneden sonra artık veri.
    InvalidJson,
    DuplicateKey(String),
    UnknownField(String),
    MissingField(&'static str),
    WrongType(&'static str),
    WrongKind,
    /// `dev_only` `true` değil.
    NotDevOnly,
    UnsupportedVersion(u64),
    UnknownAction(String),
    /// `request_id` 0 (ayrılmış) .
    InvalidRequestId,
    DurationNotPositive,
    DurationAboveMaximum,
    /// `release` isteğinde süre alanı bulunamaz.
    DurationNotAllowedForRelease,
}

impl ControlError {
    pub fn code(&self) -> &'static str {
        match self {
            ControlError::TooLarge { .. } => "too_large",
            ControlError::Empty => "empty",
            ControlError::InvalidUtf8 => "invalid_utf8",
            ControlError::InvalidJson => "invalid_json",
            ControlError::DuplicateKey(_) => "duplicate_key",
            ControlError::UnknownField(_) => "unknown_field",
            ControlError::MissingField(_) => "missing_field",
            ControlError::WrongType(_) => "wrong_type",
            ControlError::WrongKind => "wrong_kind",
            ControlError::NotDevOnly => "not_dev_only",
            ControlError::UnsupportedVersion(_) => "unsupported_version",
            ControlError::UnknownAction(_) => "unknown_action",
            ControlError::InvalidRequestId => "invalid_request_id",
            ControlError::DurationNotPositive => "duration_not_positive",
            ControlError::DurationAboveMaximum => "duration_above_maximum",
            ControlError::DurationNotAllowedForRelease => "duration_not_allowed_for_release",
        }
    }
}

impl std::fmt::Display for ControlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ControlError::TooLarge { bytes } => write!(f, "{}: {bytes} bytes", self.code()),
            ControlError::DuplicateKey(k) | ControlError::UnknownField(k) => {
                write!(f, "{}: {k}", self.code())
            }
            ControlError::MissingField(k) | ControlError::WrongType(k) => {
                write!(f, "{}: {k}", self.code())
            }
            ControlError::UnsupportedVersion(v) => write!(f, "{}: {v}", self.code()),
            ControlError::UnknownAction(a) => write!(f, "{}: {a}", self.code()),
            _ => f.write_str(self.code()),
        }
    }
}

const FIELDS: [&str; 6] = [
    "kind",
    "dev_only",
    "version",
    "action",
    "request_id",
    "duration_secs",
];

/// Kök nesnenin ham alanları; değerler henüz tür denetiminden geçmedi.
#[derive(Default)]
struct RawFields {
    values: [Option<Value>; 6],
}

struct RootVisitor;

/// Ziyaretçiden yapısal hatayı dışarı taşımak için.
#[derive(Debug)]
enum Structure {
    Duplicate(String),
    Unknown(String),
}

thread_local! {
    static STRUCTURE_ERROR: std::cell::RefCell<Option<Structure>> = const { std::cell::RefCell::new(None) };
}

impl<'de> Visitor<'de> for RootVisitor {
    type Value = RawFields;

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<RawFields, A::Error> {
        let mut raw = RawFields::default();
        // Anahtarlar tek tek okunur: serde_json'un `Value` türü yinelenen
        // anahtarda son değeri sessizce tutar; burada reddedilir.
        while let Some(key) = map.next_key::<String>()? {
            let Some(slot) = FIELDS.iter().position(|f| *f == key) else {
                STRUCTURE_ERROR.with(|e| *e.borrow_mut() = Some(Structure::Unknown(key)));
                return Err(serde::de::Error::custom("unknown field"));
            };
            if raw.values[slot].is_some() {
                STRUCTURE_ERROR.with(|e| *e.borrow_mut() = Some(Structure::Duplicate(key)));
                return Err(serde::de::Error::custom("duplicate key"));
            }
            raw.values[slot] = Some(map.next_value::<Value>()?);
        }
        Ok(raw)
    }
}

fn field<'a>(raw: &'a RawFields, name: &'static str) -> Option<&'a Value> {
    FIELDS
        .iter()
        .position(|f| *f == name)
        .and_then(|i| raw.values[i].as_ref())
}

fn required<'a>(raw: &'a RawFields, name: &'static str) -> Result<&'a Value, ControlError> {
    field(raw, name).ok_or(ControlError::MissingField(name))
}

/// Dosya içeriğini doğrulanmış isteğe çevirir.
pub fn parse(bytes: &[u8]) -> Result<ControlRequest, ControlError> {
    if bytes.len() > MAX_CONTROL_FILE_BYTES {
        return Err(ControlError::TooLarge { bytes: bytes.len() });
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| ControlError::InvalidUtf8)?;
    if text.trim().is_empty() {
        return Err(ControlError::Empty);
    }

    STRUCTURE_ERROR.with(|e| *e.borrow_mut() = None);
    let mut de = serde_json::Deserializer::from_str(text);
    let raw = match de.deserialize_map(RootVisitor) {
        Ok(raw) => raw,
        Err(_) => {
            return Err(match STRUCTURE_ERROR.with(|e| e.borrow_mut().take()) {
                Some(Structure::Duplicate(k)) => ControlError::DuplicateKey(k),
                Some(Structure::Unknown(k)) => ControlError::UnknownField(k),
                None => ControlError::InvalidJson,
            })
        }
    };
    // Nesneden sonra artık veri (ikinci nesne, çöp) kabul edilmez.
    de.end().map_err(|_| ControlError::InvalidJson)?;

    match required(&raw, "kind")? {
        Value::String(k) if k == CONTROL_KIND => {}
        Value::String(_) => return Err(ControlError::WrongKind),
        _ => return Err(ControlError::WrongType("kind")),
    }
    match required(&raw, "dev_only")? {
        Value::Bool(true) => {}
        Value::Bool(false) => return Err(ControlError::NotDevOnly),
        _ => return Err(ControlError::WrongType("dev_only")),
    }
    // Sürüm, diğer alanlar yorumlanmadan önce denetlenir.
    match required(&raw, "version")?.as_u64() {
        Some(CONTROL_FORMAT_VERSION) => {}
        Some(other) => return Err(ControlError::UnsupportedVersion(other)),
        None => return Err(ControlError::WrongType("version")),
    }
    let request_id = match required(&raw, "request_id")? {
        Value::Number(n) => n.as_u64().ok_or(ControlError::WrongType("request_id"))?,
        _ => return Err(ControlError::WrongType("request_id")),
    };
    if request_id == 0 {
        return Err(ControlError::InvalidRequestId);
    }
    let action = match required(&raw, "action")? {
        Value::String(a) => a.as_str(),
        _ => return Err(ControlError::WrongType("action")),
    };
    let duration = field(&raw, "duration_secs");
    match action {
        "apply" => {
            let duration_secs = match duration {
                None => DEFAULT_DURATION_SECS,
                Some(Value::Number(n)) => {
                    // Yalnız tamsayı: 600.0 veya 1e3 gibi yazımlar reddedilir.
                    let secs = n.as_i64().ok_or_else(|| {
                        if n.is_u64() {
                            // i64'e sığmayan pozitif tamsayı: sınırın çok üstünde.
                            ControlError::DurationAboveMaximum
                        } else {
                            ControlError::WrongType("duration_secs")
                        }
                    })?;
                    if secs <= 0 {
                        return Err(ControlError::DurationNotPositive);
                    }
                    if secs > i64::from(MAX_DURATION_SECS) {
                        return Err(ControlError::DurationAboveMaximum);
                    }
                    u32::try_from(secs).map_err(|_| ControlError::DurationAboveMaximum)?
                }
                Some(_) => return Err(ControlError::WrongType("duration_secs")),
            };
            Ok(ControlRequest::Apply {
                request_id,
                duration_secs,
            })
        }
        "release" => {
            if duration.is_some() {
                return Err(ControlError::DurationNotAllowedForRelease);
            }
            Ok(ControlRequest::Release { request_id })
        }
        other => Err(ControlError::UnknownAction(
            other.chars().take(32).collect(),
        )),
    }
}
