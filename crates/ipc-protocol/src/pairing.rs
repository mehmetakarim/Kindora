//! Cihaz eşleştirme durumu ve komutları (P2.B, ADR-0019).
//!
//! `START_PAIRING` / `CANCEL_PAIRING` **yetki vermez**: yalnız eşleştirilmemiş
//! cihazda kısa ömürlü bir kod ister ya da bekleyen isteği iptal eder. Cihazın
//! bir aileye bağlanması ebeveynin sunucudaki onayına bağlıdır. Eşleştirilmiş
//! cihazın eşleştirmesini kaldıran, politika veya kısıtlama değiştiren komut
//! **yoktur**.
//!
//! Yanıt; anahtar, imza, parmak izi, sunucu adresi veya cihaz kimliği taşımaz.

use crate::message::{is_restriction_code, now_ms};
use serde::{Deserialize, Serialize};

pub const PAIRING_SNAPSHOT_VERSION: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PairingPhase {
    /// Bulut bağlantısı bu kurulumda yapılandırılmamış.
    Disabled,
    Unpaired,
    /// Sunucudan kod isteniyor.
    Starting,
    /// Kod gösteriliyor; hiçbir ebeveyn kullanmadı.
    Pending,
    /// Bir ebeveyn kodu kullandı; onay bekleniyor.
    Claimed,
    Paired,
    /// Yapılandırılmış ama kullanılamıyor (`detail`: neden).
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RecoveryPhase {
    Starting,
    /// Kurtarma kodu gösteriliyor.
    Pending,
    /// Bir hesap kodu kullandı; cihazda onay bekleniyor.
    Claimed,
    /// Cihazda onaylandı; kanıt ya da karar bekleniyor.
    Reviewing,
}

/// Açık kurtarma başvurusu (P2.C, ADR-0020). Sonuçlanana kadar cihaz mevcut
/// ailesine bağlı kalır.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryStatus {
    pub phase: RecoveryPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_in_secs: Option<u32>,
    /// Kodu kullanan hesabın maskelenmiş adresi (yalnız `CLAIMED`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_hint: Option<String>,
}

fn is_shown_code(c: &str) -> bool {
    c.len() == 8
        && c.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingStatus {
    pub snapshot_version: u16,
    pub phase: PairingPhase,
    /// Sorun kodu (ör. `offline`, `rate_limited`, `key_unavailable`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Yalnız `PENDING`. Agent yeniden başladıysa yoktur (diske yazılmaz).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// `PENDING` / `CLAIMED` ve açık kurtarma: ebeveyn ekranındakiyle
    /// karşılaştırılacak sayı.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_in_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_name: Option<String>,
    /// Yalnız `CLAIMED`: bağlanılacak hesabın maskelenmiş adresi (yanlış hesap
    /// uyarısı için; ör. `a***e@example.test`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_hint: Option<String>,
    /// Cihazdaki ebeveyn onayı alındı (P2.C).
    #[serde(default)]
    pub locally_approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<RecoveryStatus>,
    /// Son kurtarma başvurusunun sonucu: `denied`, `cancelled`, `expired`.
    /// Üçünde de sahiplik değişmemiştir.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_result: Option<String>,
    /// Son başarılı eşitleme (Unix ms).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_sync_ms: Option<u64>,
    /// Önceki eşleştirmenin sonucu: `paired`, `rejected`, `expired`,
    /// `cancelled`, `revoked`, `recovered`, `account_not_supported`, `key_lost`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_result: Option<String>,
    /// Yalnız istek komutlarının yanıtında: `accepted`, `already_paired`,
    /// `not_paired`, `throttled`, `not_pending`, `not_available`,
    /// `recovery_open`, `account_not_supported` (günlük Windows hesabı
    /// yönetici), `account_unverified` (hesap türü okunamadı).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_result: Option<String>,
    pub computed_at_ms: u64,
}

impl PairingStatus {
    pub fn inactive(phase: PairingPhase, detail: Option<&str>) -> Self {
        PairingStatus {
            snapshot_version: PAIRING_SNAPSHOT_VERSION,
            phase,
            detail: detail.map(str::to_owned),
            code: None,
            check_number: None,
            expires_in_secs: None,
            device_name: None,
            family_name: None,
            child_name: None,
            owner_hint: None,
            locally_approved: false,
            recovery: None,
            recovery_result: None,
            last_sync_ms: None,
            last_result: None,
            request_result: None,
            computed_at_ms: now_ms(),
        }
    }

    /// Tüketici tarafı tutarlılık denetimi. Hata kodu döner.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.snapshot_version != PAIRING_SNAPSHOT_VERSION {
            return Err("unsupported_snapshot_version");
        }
        if [
            &self.detail,
            &self.last_result,
            &self.request_result,
            &self.recovery_result,
        ]
        .into_iter()
        .flatten()
        .any(|c| !is_restriction_code(c))
        {
            return Err("invalid_code");
        }
        if self
            .code
            .as_ref()
            .is_some_and(|c| self.phase != PairingPhase::Pending || !is_shown_code(c))
        {
            return Err("invalid_pairing_code");
        }
        if self.owner_hint.is_some() && self.phase != PairingPhase::Claimed {
            return Err("unexpected_owner_hint");
        }
        let recovery_hint = match &self.recovery {
            None => &None,
            Some(r) => {
                if self.phase != PairingPhase::Paired
                    || (r.owner_hint.is_some() && r.phase != RecoveryPhase::Claimed)
                    || r.code
                        .as_ref()
                        .is_some_and(|c| r.phase != RecoveryPhase::Pending || !is_shown_code(c))
                {
                    return Err("invalid_recovery");
                }
                &r.owner_hint
            }
        };
        if self
            .check_number
            .as_ref()
            .is_some_and(|c| c.len() != 6 || !c.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err("invalid_check_number");
        }
        if [
            &self.device_name,
            &self.family_name,
            &self.child_name,
            &self.owner_hint,
            recovery_hint,
        ]
        .into_iter()
        .flatten()
        .any(|n| n.is_empty() || n.chars().count() > 60 || n.chars().any(char::is_control))
        {
            return Err("invalid_name");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Payload, Response, MAX_MESSAGE_BYTES};

    fn full() -> PairingStatus {
        // En uzun adlar: 60 karakter, karakter başına 4 bayt.
        let name = "🙂".repeat(60);
        PairingStatus {
            code: Some("ABCD2345".into()),
            check_number: Some("012345".into()),
            expires_in_secs: Some(600),
            device_name: Some(name.clone()),
            family_name: Some(name.clone()),
            child_name: Some(name),
            last_sync_ms: Some(u64::MAX),
            last_result: Some("cancelled".into()),
            request_result: Some("already_paired".into()),
            ..PairingStatus::inactive(PairingPhase::Pending, Some("key_unavailable"))
        }
    }

    #[test]
    fn the_largest_status_fits_in_one_message() {
        let s = full();
        assert_eq!(s.validate(), Ok(()));
        let bytes = Response::ok(&"m".repeat(64), Payload::Pairing(Box::new(s))).to_bytes();
        assert!(bytes.len() < MAX_MESSAGE_BYTES / 2, "{}", bytes.len());
    }

    #[test]
    fn inconsistent_statuses_are_refused() {
        let cases: [fn(&mut PairingStatus); 7] = [
            |s| s.owner_hint = Some("a***e@example.test".into()), // yalnız CLAIMED'de
            |s| {
                s.recovery = Some(RecoveryStatus {
                    phase: RecoveryPhase::Starting,
                    code: None,
                    expires_in_secs: None,
                    owner_hint: None,
                })
            }, // yalnız PAIRED'de
            |s| s.phase = PairingPhase::Paired,                   // kod yalnız PENDING'de
            |s| s.code = Some("abcd2345".into()),
            |s| s.check_number = Some("12345".into()),
            |s| s.family_name = Some("a\nb".into()),
            |s| s.detail = Some("C:\\x".into()),
        ];
        for change in cases {
            let mut s = full();
            change(&mut s);
            assert!(s.validate().is_err(), "{s:?}");
        }
    }
}
