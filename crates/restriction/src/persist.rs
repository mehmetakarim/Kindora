//! Kısıtlama durumunun kalıcı biçimi (JSON).
//!
//! Bu modül yalnız biçimi tanımlar; nereye yazılacağı (SQLite v2, P1.E.3)
//! kapsam dışıdır. Çözümleme katıdır: bilinmeyen alan, eksik alan, yanlış tür
//! veya bilinmeyen sürüm reddedilir ve çağıran fail-open uygular.

use crate::types::{ClockEpoch, RestrictionReason, RestrictionState};
use serde::{Deserialize, Serialize};

/// Kalıcı biçimin sürümü. Farklı sürüm okunmaz.
pub const STATE_VERSION: u32 = 1;
/// Kayıt metni için üst sınır; daha büyüğü çözümlenmeden reddedilir.
pub const MAX_STATE_BYTES: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersistedState {
    pub version: u32,
    /// `None`: kısıtlama yok. Alan zorunludur; yokluğu açıkça `null` yazılır
    /// (eksik alan "kısıtlama yok" sayılmaz, kayıt geçersizdir).
    #[serde(deserialize_with = "required_option")]
    pub restriction: Option<PersistedRestriction>,
}

fn required_option<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersistedRestriction {
    pub reason: RestrictionReason,
    pub request_id: u64,
    pub requested_secs: u32,
    pub consumed_ms: u64,
    pub applied_wall_ms: u64,
    pub hard_deadline_wall_ms: u64,
    /// Son gözlenen duvar saati (dönemler arası tek kanıt).
    pub last_wall_ms: u64,
    /// Son gözlenen monoton saat; yalnız aynı `epoch` içinde anlamlıdır.
    pub last_mono_ms: u64,
    pub epoch: ClockEpoch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// Bozuk JSON, eksik/bilinmeyen alan, yanlış tür veya aşırı büyük kayıt.
    Invalid,
    UnknownVersion,
}

impl PersistedState {
    pub fn from_state(state: &RestrictionState) -> Self {
        PersistedState {
            version: STATE_VERSION,
            restriction: match state {
                RestrictionState::Free => None,
                RestrictionState::Restricted(r) => Some(PersistedRestriction {
                    reason: r.reason,
                    request_id: r.request_id,
                    requested_secs: r.requested_secs,
                    consumed_ms: r.consumed_ms,
                    applied_wall_ms: r.applied_wall_ms,
                    hard_deadline_wall_ms: r.hard_deadline_wall_ms,
                    last_wall_ms: r.last_wall_ms,
                    last_mono_ms: r.last_mono_ms,
                    epoch: r.epoch,
                }),
            },
        }
    }

    pub fn to_json(&self) -> String {
        // Yalnız tamsayı ve enum alanları: serileştirme başarısız olamaz.
        serde_json::to_string(self).unwrap_or_default()
    }
}

/// Kayıt metnini çözümler. Sürüm, gövdeden önce denetlenir: bilinmeyen sürümün
/// alanları yorumlanmaz.
pub fn parse(text: &str) -> Result<PersistedState, ParseError> {
    if text.len() > MAX_STATE_BYTES {
        return Err(ParseError::Invalid);
    }
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| ParseError::Invalid)?;
    let version = value
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .ok_or(ParseError::Invalid)?;
    if version != u64::from(STATE_VERSION) {
        return Err(ParseError::UnknownVersion);
    }
    serde_json::from_value(value).map_err(|_| ParseError::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_state_round_trips_and_strict_parsing_rejects_noise() {
        let free = PersistedState::from_state(&RestrictionState::Free);
        assert_eq!(free.to_json(), r#"{"version":1,"restriction":null}"#);
        assert_eq!(parse(&free.to_json()), Ok(free));

        for bad in [
            "",
            "{",
            "null",
            "[]",
            r#"{"restriction":null}"#,
            r#"{"version":"1","restriction":null}"#,
            r#"{"version":1}"#,
            r#"{"version":1,"restriction":null,"extra":1}"#,
            r#"{"version":1,"restriction":{"reason":"DEV_FILE"}}"#,
        ] {
            assert_eq!(parse(bad), Err(ParseError::Invalid), "{bad}");
        }
        for unknown in [
            r#"{"version":0,"restriction":null}"#,
            r#"{"version":2,"restriction":{"anything":true}}"#,
        ] {
            assert_eq!(parse(unknown), Err(ParseError::UnknownVersion), "{unknown}");
        }
        let huge = format!(
            r#"{{"version":1,"restriction":null,"pad":"{}"}}"#,
            "x".repeat(5000)
        );
        assert_eq!(parse(&huge), Err(ParseError::Invalid));
    }
}
