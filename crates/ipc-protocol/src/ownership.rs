//! Cihazdaki sahiplik onayı dosyası (P2.C, ADR-0020).
//!
//! Onay **IPC ile verilemez**: çocuk süreci agent'a bağlanabildiği için komut
//! güvenilir bir onay olamaz. Tek yol, agent klasöründeki bu dosyadır; klasöre
//! yalnız yönetici yazabilir ve agent her okumada dosya izinlerini denetler
//! (`restriction_control::load_bytes`).
//!
//! Yönetici izni tek başına **yetmez**: dosya, yalnız kodu kullanan doğrulanmış
//! ebeveyn hesabına gösterilen tek kullanımlık onay anahtarını taşır; anahtarı
//! sunucu denetler.

use serde::{Deserialize, Serialize};

pub const OWNERSHIP_APPROVAL_FILE_NAME: &str = "kindora-ownership-approval.json";
pub const MAX_OWNERSHIP_APPROVAL_BYTES: usize = 512;
const KIND: &str = "kindora-ownership-approval";
const FORMAT_VERSION: u32 = 1;
const APPROVAL_KEY_CHARS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalSubject {
    Pairing,
    Recovery,
}

impl ApprovalSubject {
    pub fn as_str(self) -> &'static str {
        match self {
            ApprovalSubject::Pairing => "pairing",
            ApprovalSubject::Recovery => "recovery",
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    kind: String,
    format_version: u32,
    subject: ApprovalSubject,
    check_number: String,
    approval_key: String,
}

/// `Debug` anahtarı yazmaz.
#[derive(Clone, PartialEq, Eq)]
pub struct OwnershipApproval {
    pub subject: ApprovalSubject,
    /// Onaylanan isteğin denetim sayısı: eski dosya yeni isteğe uygulanmaz.
    pub check_number: String,
    pub approval_key: String,
}

impl std::fmt::Debug for OwnershipApproval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "OwnershipApproval({})", self.subject.as_str())
    }
}

impl OwnershipApproval {
    /// Elle yazılan anahtarı temizler ve biçimleri denetler.
    pub fn new(
        subject: ApprovalSubject,
        check_number: &str,
        approval_key: &str,
    ) -> Result<Self, &'static str> {
        if check_number.len() != 6 || !check_number.bytes().all(|b| b.is_ascii_digit()) {
            return Err("invalid_check_number");
        }
        let key: String = approval_key
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_ascii_uppercase())
            .collect();
        let valid = key.len() == APPROVAL_KEY_CHARS
            && key
                .bytes()
                .all(|b| (b.is_ascii_digit() || b.is_ascii_uppercase()) && !b"01IO".contains(&b));
        if !valid {
            return Err("invalid_approval_key");
        }
        Ok(OwnershipApproval {
            subject,
            check_number: check_number.to_owned(),
            approval_key: key,
        })
    }

    pub fn encode(&self) -> String {
        serde_json::to_string(&File {
            kind: KIND.into(),
            format_version: FORMAT_VERSION,
            subject: self.subject,
            check_number: self.check_number.clone(),
            approval_key: self.approval_key.clone(),
        })
        .unwrap_or_default()
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_OWNERSHIP_APPROVAL_BYTES {
            return Err("approval_too_large");
        }
        let f: File = serde_json::from_slice(bytes).map_err(|_| "approval_invalid")?;
        if f.kind != KIND || f.format_version != FORMAT_VERSION {
            return Err("approval_unsupported");
        }
        Self::new(f.subject, &f.check_number, &f.approval_key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approvals_round_trip_and_hide_their_key() {
        let a = OwnershipApproval::new(ApprovalSubject::Pairing, "012345", "abcd-2345 efgh-6789")
            .unwrap();
        assert_eq!(a.approval_key, "ABCD2345EFGH6789");
        assert!(a.encode().len() < MAX_OWNERSHIP_APPROVAL_BYTES);
        assert_eq!(
            OwnershipApproval::parse(a.encode().as_bytes()),
            Ok(a.clone())
        );
        assert!(!format!("{a:?}").contains("ABCD"));
    }

    #[test]
    fn anything_else_is_refused() {
        let new = |c, k| OwnershipApproval::new(ApprovalSubject::Pairing, c, k);
        assert!(new("12345", "ABCD2345EFGH6789").is_err());
        for key in ["", "ABCD2345", "ABCD2345EFGH678O", "ABCD2345EFGH67899"] {
            assert!(new("012345", key).is_err(), "{key}");
        }
        let good = new("012345", "ABCD2345EFGH6789").unwrap().encode();
        for bad in [
            good.replace("\"format_version\":1", "\"format_version\":2"),
            good.replace(
                "kindora-ownership-approval",
                "kindora-parent-policy-request",
            ),
            good.replace("\"pairing\"", "\"owner\""),
            good.replace('{', "{\"family_id\":\"x\","),
            " ".repeat(600),
        ] {
            assert!(OwnershipApproval::parse(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
