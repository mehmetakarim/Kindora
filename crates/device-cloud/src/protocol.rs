//! İmzalı istek biçimi ve sunucu yanıtları.
//!
//! TypeScript eşi: `supabase/functions/device/verify.ts`. İmzalanan metin iki
//! tarafta aynı olmalıdır; uyum, gerçek yerel Supabase'e karşı testle sınanır.

use crate::{KeyError, KeyStore};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const SIGNATURE_VERSION: &str = "KINDORA-DEVICE-V1";
pub const MAX_REPLY_BYTES: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    PairingStart,
    PairingStatus,
    PairingCancel,
    Sync,
    LocalApproval,
    RecoveryStart,
    RecoveryStatus,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Action::PairingStart => "pairing-start",
            Action::PairingStatus => "pairing-status",
            Action::PairingCancel => "pairing-cancel",
            Action::Sync => "sync",
            Action::LocalApproval => "local-approval",
            Action::RecoveryStart => "recovery-start",
            Action::RecoveryStatus => "recovery-status",
        }
    }

    pub const ALL: [Action; 7] = [
        Action::PairingStart,
        Action::PairingStatus,
        Action::PairingCancel,
        Action::Sync,
        Action::LocalApproval,
        Action::RecoveryStart,
        Action::RecoveryStatus,
    ];

    pub fn from_name(name: &str) -> Option<Action> {
        Self::ALL.into_iter().find(|a| a.as_str() == name)
    }
}

pub fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn thumbprint(public_key: &[u8; 65]) -> String {
    b64(&Sha256::digest(public_key))
}

/// Çocuk ve ebeveyn ekranında karşılaştırılan 6 haneli denetim sayısı. Cihaz
/// bunu kendi anahtarından hesaplar; sunucudan almaz.
pub fn check_number(public_key: &[u8; 65]) -> String {
    let h = Sha256::digest(public_key);
    let n = u32::from_be_bytes([h[0], h[1], h[2], h[3]]);
    format!("{:06}", n % 1_000_000)
}

pub fn signing_text(
    action: Action,
    key: &str,
    timestamp_ms: u64,
    nonce: &str,
    body: &[u8],
) -> String {
    [
        SIGNATURE_VERSION,
        action.as_str(),
        key,
        &timestamp_ms.to_string(),
        nonce,
        &b64(&Sha256::digest(body)),
    ]
    .join("\n")
}

pub fn signed_headers(
    keys: &dyn KeyStore,
    key_name: &str,
    action: Action,
    timestamp_ms: u64,
    nonce: [u8; 16],
    body: &[u8],
) -> Result<Vec<(&'static str, String)>, KeyError> {
    let thumb = thumbprint(&keys.public_key(key_name)?);
    let nonce = b64(&nonce);
    let text = signing_text(action, &thumb, timestamp_ms, &nonce, body);
    let signature = keys.sign(key_name, text.as_bytes())?;
    Ok(vec![
        ("x-kindora-key", thumb),
        ("x-kindora-timestamp", timestamp_ms.to_string()),
        ("x-kindora-nonce", nonce),
        ("x-kindora-signature", b64(&signature)),
    ])
}

#[derive(Debug, Serialize)]
pub struct StartBody<'a> {
    pub public_key: String,
    pub device_name: &'a str,
    pub platform: &'a str,
    pub agent_version: &'a str,
}

#[derive(Debug, Serialize)]
pub struct PairingBody<'a> {
    pub pairing_id: &'a str,
}

#[derive(Debug, Serialize)]
pub struct SyncBody<'a> {
    pub agent_version: &'a str,
}

#[derive(Debug, Serialize)]
pub struct EmptyBody {}

/// Cihazda yönetici izniyle girilen onay anahtarı (P2.C). `account_kind`:
/// eşleştirmeyi isteyen Windows hesabının türü.
#[derive(Serialize)]
pub struct ApprovalBody<'a> {
    pub subject: &'a str,
    pub approval_key: &'a str,
    pub account_kind: &'a str,
}

#[derive(Debug, Serialize)]
pub struct RecoveryBody<'a> {
    pub recovery_id: &'a str,
}

/// Sunucu yanıtı. Bütün alanlar isteğe bağlı okunur; hangi alanın zorunlu
/// olduğunu ve biçimini aşağıdaki denetimler belirler.
#[derive(Debug, Default, Deserialize)]
struct RawReply {
    ok: Option<bool>,
    error: Option<String>,
    server_time_ms: Option<u64>,
    pairing_id: Option<String>,
    code: Option<String>,
    expires_in_secs: Option<u32>,
    status: Option<String>,
    device_id: Option<String>,
    device_name: Option<String>,
    family_name: Option<String>,
    child_name: Option<String>,
    policy_version: Option<u32>,
    recovery_id: Option<String>,
    owner_hint: Option<String>,
    locally_approved: Option<bool>,
}

/// Sunucunun bilinen ret kodları. Tanınmayan her şey [`Failure::Unavailable`]:
/// belirsiz yanıt eşleştirmeyi kaldırmaz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Unavailable,
    /// Cihaz saati sapmış; sunucunun saati (ms).
    StaleTimestamp(u64),
    RateLimited,
    DeviceRevoked,
    UnknownPairing,
    PairingClosed,
    /// Onay anahtarı bu isteğe ait değil.
    WrongApproval,
    /// Günlük Windows hesabı bu sürümde sahiplenmeye uygun değil.
    AccountNotSupported,
    RecoveryOpen,
    RecoveryClosed,
    UnknownRecovery,
    /// Yanıt geldi ama biçimi geçersiz.
    InvalidReply,
}

impl Failure {
    pub fn code(self) -> &'static str {
        match self {
            Failure::Unavailable => "unavailable",
            Failure::StaleTimestamp(_) => "stale_timestamp",
            Failure::RateLimited => "rate_limited",
            Failure::DeviceRevoked => "device_revoked",
            Failure::UnknownPairing => "unknown_pairing",
            Failure::PairingClosed => "pairing_closed",
            Failure::WrongApproval => "wrong_approval",
            Failure::AccountNotSupported => "account_not_supported",
            Failure::RecoveryOpen => "recovery_open",
            Failure::RecoveryClosed => "recovery_closed",
            Failure::UnknownRecovery => "unknown_recovery",
            Failure::InvalidReply => "invalid_reply",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub pairing_id: String,
    pub code: String,
    pub expires_in_secs: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub device_id: String,
    pub device_name: String,
    pub family_name: String,
    pub child_name: String,
}

/// Kod kullanıldı; cihazda onay bekleniyor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    /// Hesabın maskelenmiş adresi.
    pub owner_hint: Option<String>,
    pub locally_approved: bool,
    pub expires_in_secs: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryState {
    Pending,
    Claimed(Claim),
    Reviewing,
    /// Eski bağ sunucuda kapatıldı.
    Released,
    Denied,
    Cancelled,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingState {
    Pending,
    Claimed(Claim),
    Approved(Identity),
    Rejected,
    Cancelled,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Synced {
    pub device_id: String,
    pub device_name: String,
    /// Sunucuda atanmış politika sürümü (0: yok). Yalnız bilgi; uygulanmaz.
    pub policy_version: u32,
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

fn is_code(s: &str) -> bool {
    s.len() == 8
        && s.bytes()
            .all(|b| (b.is_ascii_digit() || b.is_ascii_uppercase()) && !b"01IO".contains(&b))
}

/// Ekranda gösterilecek ad: 1–60 karakter, denetim karakteri yok.
pub fn is_display_name(s: &str) -> bool {
    let n = s.chars().count();
    (1..=60).contains(&n) && s.trim() == s && !s.chars().any(char::is_control)
}

fn read(status: u16, body: &[u8]) -> Result<RawReply, Failure> {
    if body.len() > MAX_REPLY_BYTES {
        return Err(Failure::InvalidReply);
    }
    let raw: RawReply = match serde_json::from_slice(body) {
        Ok(r) => r,
        // Vekil sunucu ya da ağ geçidi hatası JSON olmayabilir.
        Err(_) if status != 200 => return Err(Failure::Unavailable),
        Err(_) => return Err(Failure::InvalidReply),
    };
    if status == 200 {
        return if raw.ok == Some(true) {
            Ok(raw)
        } else {
            Err(Failure::InvalidReply)
        };
    }
    // Durum ve kod birlikte eşleşmelidir.
    Err(
        match (
            status,
            raw.error.as_deref().unwrap_or(""),
            raw.server_time_ms,
        ) {
            (401, "stale_timestamp", Some(t)) => Failure::StaleTimestamp(t),
            (429, "rate_limited", _) => Failure::RateLimited,
            (403, "device_revoked", _) => Failure::DeviceRevoked,
            (404, "unknown_pairing", _) => Failure::UnknownPairing,
            (409, "pairing_closed", _) => Failure::PairingClosed,
            (403, "wrong_approval", _) => Failure::WrongApproval,
            (403, "account_not_supported", _) => Failure::AccountNotSupported,
            (409, "recovery_open", _) => Failure::RecoveryOpen,
            (409, "recovery_closed", _) => Failure::RecoveryClosed,
            (404, "unknown_recovery", _) => Failure::UnknownRecovery,
            _ => Failure::Unavailable,
        },
    )
}

fn checked(v: Option<String>, valid: fn(&str) -> bool) -> Result<String, Failure> {
    v.filter(|s| valid(s)).ok_or(Failure::InvalidReply)
}

pub fn read_start(status: u16, body: &[u8]) -> Result<Started, Failure> {
    started(read(status, body)?)
}

fn started(r: RawReply) -> Result<Started, Failure> {
    Ok(Started {
        pairing_id: checked(r.pairing_id, is_uuid)?,
        code: checked(r.code, is_code)?,
        expires_in_secs: r
            .expires_in_secs
            .filter(|s| (1..=3600).contains(s))
            .ok_or(Failure::InvalidReply)?,
    })
}

/// `recovery-start` yanıtı; `pairing_id` yerine `recovery_id` taşır.
pub fn read_recovery_start(status: u16, body: &[u8]) -> Result<Started, Failure> {
    let mut r = read(status, body)?;
    r.pairing_id = r.recovery_id.take();
    started(r)
}

fn claim(r: RawReply) -> Result<Claim, Failure> {
    if r.owner_hint.as_deref().is_some_and(|h| !is_display_name(h)) {
        return Err(Failure::InvalidReply);
    }
    Ok(Claim {
        owner_hint: r.owner_hint,
        locally_approved: r.locally_approved == Some(true),
        expires_in_secs: r.expires_in_secs.map(|s| s.min(3600)),
    })
}

pub fn read_recovery_status(status: u16, body: &[u8]) -> Result<RecoveryState, Failure> {
    let r = read(status, body)?;
    Ok(match r.status.as_deref() {
        Some("pending") => RecoveryState::Pending,
        Some("claimed") => RecoveryState::Claimed(claim(r)?),
        Some("reviewing") => RecoveryState::Reviewing,
        Some("released") => RecoveryState::Released,
        Some("denied") => RecoveryState::Denied,
        Some("cancelled") => RecoveryState::Cancelled,
        Some("expired") => RecoveryState::Expired,
        _ => return Err(Failure::InvalidReply),
    })
}

pub fn read_status(status: u16, body: &[u8]) -> Result<PairingState, Failure> {
    let r = read(status, body)?;
    Ok(match r.status.as_deref() {
        Some("pending") => PairingState::Pending,
        Some("claimed") => PairingState::Claimed(claim(r)?),
        Some("rejected") => PairingState::Rejected,
        Some("cancelled") => PairingState::Cancelled,
        Some("expired") => PairingState::Expired,
        Some("approved") => PairingState::Approved(Identity {
            device_id: checked(r.device_id, is_uuid)?,
            device_name: checked(r.device_name, is_display_name)?,
            family_name: checked(r.family_name, is_display_name)?,
            child_name: checked(r.child_name, is_display_name)?,
        }),
        _ => return Err(Failure::InvalidReply),
    })
}

pub fn read_cancel(status: u16, body: &[u8]) -> Result<(), Failure> {
    read(status, body).map(|_| ())
}

pub fn read_sync(status: u16, body: &[u8]) -> Result<Synced, Failure> {
    let r = read(status, body)?;
    Ok(Synced {
        device_id: checked(r.device_id, is_uuid)?,
        device_name: checked(r.device_name, is_display_name)?,
        policy_version: r
            .policy_version
            .filter(|v| *v <= i32::MAX as u32)
            .ok_or(Failure::InvalidReply)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signing_text_is_stable() {
        // Aynı değerler TypeScript tarafında da sınanır (verify.test.ts).
        let key = [4u8; 65];
        assert_eq!(
            signing_text(Action::Sync, &thumbprint(&key), 1_798_000_000_123, "bm9uY2U", b"{}"),
            "KINDORA-DEVICE-V1\nsync\nm9qVvaHvjxth9tRyI_ShGQuZUH122OQ0l7t7F25Zy2U\n1798000000123\nbm9uY2U\nRBNvo1WzZ4oRRq0W9-hknpT7T8If536DEMBg9hyq_4o"
        );
        assert_eq!(check_number(&key), "793661");
    }

    #[test]
    fn untrusted_replies_are_validated() {
        let id = "0b7e1a52-3c1d-4f5e-8a9b-0c1d2e3f4a5b";
        let start = |id: &str, code: &str, secs: u32| {
            read_start(
                200,
                format!(
                    r#"{{"ok":true,"pairing_id":"{id}","code":"{code}","expires_in_secs":{secs}}}"#
                )
                .as_bytes(),
            )
        };
        assert!(start(id, "ABCD2345", 600).is_ok());
        for (i, c, s) in [
            ("../../x", "ABCD2345", 600),
            (id, "ABCD0123", 600),
            (id, "<b>12345", 600),
            (id, "ABCD2345", 0),
            (id, "ABCD2345", 999_999),
        ] {
            assert_eq!(start(i, c, s), Err(Failure::InvalidReply));
        }
        let long = "x".repeat(61);
        for bad in ["", "a\u{7}b", " a", long.as_str()] {
            let body = serde_json::json!({"ok": true, "status": "approved", "device_id": id,
                "device_name": "PC", "family_name": bad, "child_name": "c"});
            assert_eq!(
                read_status(200, body.to_string().as_bytes()),
                Err(Failure::InvalidReply)
            );
        }
        assert_eq!(read_sync(200, b"<html>"), Err(Failure::InvalidReply));
        assert_eq!(
            read_sync(200, &vec![b' '; MAX_REPLY_BYTES + 1]),
            Err(Failure::InvalidReply)
        );
        assert_eq!(
            read_sync(200, br#"{"ok":false}"#),
            Err(Failure::InvalidReply)
        );
    }

    #[test]
    fn only_an_explicit_revocation_revokes() {
        let revoked = br#"{"ok":false,"error":"device_revoked"}"#;
        assert_eq!(read_sync(403, revoked), Err(Failure::DeviceRevoked));
        // Aynı kod başka durumla, başka kod aynı durumla ya da boş gövde: belirsiz.
        for (status, body) in [
            (500, &revoked[..]),
            (403, br#"{"error":"forbidden"}"#),
            (403, b""),
            (401, br#"{"ok":false,"error":"unknown_device"}"#),
            (502, b"<html>bad gateway</html>"),
        ] {
            assert_eq!(read_sync(status, body), Err(Failure::Unavailable));
        }
    }
}
