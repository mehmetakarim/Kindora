//! Ebeveyn politika yönetimi tel türleri (P2.A, ADR-0018).
//!
//! IPC'de **yazma komutu yoktur**: `GET_POLICY` ve `PREVIEW_POLICY` salt
//! okunurdur. Politika yalnız agent klasöründeki, yöneticinin yazabildiği
//! istek dosyasıyla değişir (agent'ta `--dev-parent-policy` kapısı açıksa).
//!
//! [`PolicyRules`] hem istek dosyasında hem bu yanıtlarda kullanılan kural
//! belgesidir; ileride sunucudan (Supabase) gelecek politikanın `rules`
//! alanıyla aynı biçimdedir.

use crate::message::{PolicyEvaluation, PolicySource, PolicyStatus};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const POLICY_ADMIN_SNAPSHOT_VERSION: u16 = 1;
pub const POLICY_DOCUMENT_SCHEMA_VERSION: u16 = 1;
/// `GET_POLICY` yanıtında taşınan en fazla geçmiş kaydı.
pub const MAX_POLICY_HISTORY: usize = 5;
pub const MAX_POLICY_ID_LEN: usize = 64;

/// Politika isteği dosyası: agent'ın kurulum klasöründe, yalnız yöneticinin
/// yazabildiği dosya. Panel yazar, agent güven denetiminden geçirip okur.
pub const POLICY_REQUEST_FILE_NAME: &str = "kindora-parent-policy-request.json";
pub const POLICY_REQUEST_KIND: &str = "kindora-parent-policy-request";
pub const POLICY_REQUEST_FORMAT_VERSION: u64 = 1;
pub const MAX_POLICY_REQUEST_FILE_BYTES: usize = 4096;
/// JavaScript'in güvenle taşıyabildiği en büyük tam sayı (istek kimliği sınırı).
pub const MAX_POLICY_REQUEST_ID: u64 = (1 << 53) - 1;

/// İstek dosyasının içeriği (panel ve testler aynı biçimi üretir).
pub fn encode_policy_request(request_id: u64, base_revision: u32, rules: &PolicyRules) -> String {
    format!(
        "{{\"kind\":\"{POLICY_REQUEST_KIND}\",\"format_version\":{POLICY_REQUEST_FORMAT_VERSION},\"request_id\":{request_id},\"base_revision\":{base_revision},\"rules\":{}}}",
        serde_json::to_string(rules).expect("rules serialize")
    )
}

/// `HH:MM` çiftleri (bitiş için `24:00` geçerli).
pub type HourRanges = Vec<[String; 2]>;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AllowedHours {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekday: Option<HourRanges>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekend: Option<HourRanges>,
}

/// Tek bir günün kuralı; verilen alan genel kuralın yerine geçer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DayRules {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_hours: Option<HourRanges>,
}

/// Süre kuralları belgesi (ADR-0017 modeli). Öncelik: `schedule.<gün>` →
/// `weekday_*` / `weekend_*` → `daily_limit_secs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyRules {
    pub daily_limit_secs: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekday_limit_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekend_limit_secs: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_hours: Option<AllowedHours>,
    /// Gün adları: `mon` … `sun`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<BTreeMap<String, DayRules>>,
    pub break_interval_secs: u32,
    pub break_duration_secs: u32,
    pub first_warning_secs: u32,
    pub final_warning_secs: u32,
    pub idle_threshold_secs: u32,
}

/// Politika yazma kapısının durumu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PolicyWriteGate {
    /// Varsayılan: agent hiçbir politika isteğini okumaz.
    Disabled,
    /// DEV kapısı açık: agent klasöründeki, yalnız yöneticinin yazabildiği
    /// istek dosyası kabul edilir. **Ebeveyn kimlik doğrulaması değildir.**
    DevAdminFile,
    /// Kapı istendi ama kullanılamıyor (ör. platform, depo); `gate_detail`.
    Unavailable,
}

/// Bir politika isteğinin sonucu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PolicyChangeOutcome {
    Applied,
    /// Kurallar geçersiz; önceki politika sürüyor.
    RejectedInvalid,
    /// `base_revision` güncel sürümle eşleşmedi (eşzamanlı düzenleme).
    RejectedConflict,
    /// Dosya veya klasör güven denetiminden geçmedi.
    RejectedUntrusted,
    /// Kayıt yazılamadı; önceki politika sürüyor.
    FailedStore,
}

impl PolicyChangeOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            PolicyChangeOutcome::Applied => "APPLIED",
            PolicyChangeOutcome::RejectedInvalid => "REJECTED_INVALID",
            PolicyChangeOutcome::RejectedConflict => "REJECTED_CONFLICT",
            PolicyChangeOutcome::RejectedUntrusted => "REJECTED_UNTRUSTED",
            PolicyChangeOutcome::FailedStore => "FAILED_STORE",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            PolicyChangeOutcome::Applied,
            PolicyChangeOutcome::RejectedInvalid,
            PolicyChangeOutcome::RejectedConflict,
            PolicyChangeOutcome::RejectedUntrusted,
            PolicyChangeOutcome::FailedStore,
        ]
        .into_iter()
        .find(|o| o.as_str() == s)
    }
}

/// Değişiklik geçmişi kaydı (denetim izi).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyChange {
    pub at_ms: u64,
    pub request_id: u64,
    pub outcome: PolicyChangeOutcome,
    /// Tanılama kodu (ör. `weekday_limit_secs_out_of_range`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub from_revision: u32,
    /// Uygulanan değişiklikte yeni sürüm; reddedilende `from_revision`.
    pub to_revision: u32,
    /// Değişikliği yetkilendiren yol (ör. `DEV_ADMIN_FILE`).
    pub authority: String,
}

/// Yönetilen politikanın kimlik ve güncelleme bilgisi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedPolicyMeta {
    pub schema_version: u16,
    pub policy_id: String,
    pub revision: u32,
    /// Cihaz / çocuk ilişkisi. Yerel kapsamda boştur; eşleştirme (ADR-0008)
    /// geldiğinde sunucu kimlikleriyle dolar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub child_id: Option<String>,
    pub updated_at_ms: u64,
    pub updated_by: String,
}

/// `GET_POLICY` yanıtı: yürürlükteki kurallar, yazma kapısı ve geçmiş.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyAdminStatus {
    pub snapshot_version: u16,
    pub write_gate: PolicyWriteGate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate_detail: Option<String>,
    /// Yürürlükteki politikanın kaynağı ve durumu.
    pub source: PolicySource,
    pub policy_status: PolicyStatus,
    /// Yürürlükteki sürüm. Yönetilen politika varsa onun sürümüdür ve bir
    /// sonraki isteğin `base_revision` değeridir; yoksa 0 gönderilir.
    pub base_revision: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed: Option<ManagedPolicyMeta>,
    /// Yürürlükteki kurallar (normalleştirilmiş).
    pub rules: PolicyRules,
    /// Agent'ın gördüğü son istek ve sonucu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_request: Option<PolicyChange>,
    /// En yeni önce; en çok [`MAX_POLICY_HISTORY`].
    pub history: Vec<PolicyChange>,
    pub computed_at_ms: u64,
}

/// Bir günün yürürlükteki kuralı (önizleme tablosu).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayPreview {
    pub limit_secs: u32,
    /// `None`: saat kısıtı yok; boş: o gün izinli saat yok.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub windows: Option<Vec<[u16; 2]>>,
}

/// `PREVIEW_POLICY` yanıtı: taslağın agent'taki doğrulaması ve P1.F
/// değerlendirmesi (bugünün gerçek kullanımıyla). Hiçbir şeyi değiştirmez.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyPreview {
    pub valid: bool,
    /// Geçersizse hata kodu ve kısa ayrıntı.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_detail: Option<String>,
    /// Taslak şu an yürürlükte olsaydı sonuç.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluation: Option<PolicyEvaluation>,
    /// Pazartesi … Pazar için yürürlükteki kurallar (7 öğe).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub week: Option<Vec<DayPreview>>,
    /// Mola aşaması taslağa göre: sonraki molaya kalan aktif kullanım.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_break_in_secs: Option<u64>,
    pub computed_at_ms: u64,
}

impl PolicyPreview {
    pub fn invalid(error: &str, detail: String, computed_at_ms: u64) -> Self {
        PolicyPreview {
            valid: false,
            error: Some(error.to_owned()),
            error_detail: Some(detail.chars().take(160).collect()),
            evaluation: None,
            week: None,
            next_break_in_secs: None,
            computed_at_ms,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::*;
    use crate::MAX_MESSAGE_BYTES;

    /// En büyük kural belgesi: 7 gün × 4 aralık, bütün isteğe bağlı alanlar.
    fn largest_rules() -> PolicyRules {
        let ranges: HourRanges = vec![
            ["00:00".into(), "05:59".into()],
            ["06:00".into(), "11:59".into()],
            ["12:00".into(), "17:59".into()],
            ["18:00".into(), "24:00".into()],
        ];
        let day = DayRules {
            limit_secs: Some(86_400),
            allowed_hours: Some(ranges.clone()),
        };
        PolicyRules {
            daily_limit_secs: 86_400,
            weekday_limit_secs: Some(86_400),
            weekend_limit_secs: Some(86_400),
            allowed_hours: Some(AllowedHours {
                weekday: Some(ranges.clone()),
                weekend: Some(ranges),
            }),
            schedule: Some(
                ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
                    .iter()
                    .map(|d| ((*d).to_owned(), day.clone()))
                    .collect(),
            ),
            break_interval_secs: 14_400,
            break_duration_secs: 3_600,
            first_warning_secs: 1_800,
            final_warning_secs: 600,
            idle_threshold_secs: 3_600,
        }
    }

    fn change() -> PolicyChange {
        PolicyChange {
            at_ms: u64::MAX,
            request_id: u64::MAX,
            outcome: PolicyChangeOutcome::RejectedUntrusted,
            code: Some("x".repeat(48)),
            from_revision: u32::MAX,
            to_revision: u32::MAX,
            authority: "DEV_ADMIN_FILE".into(),
        }
    }

    #[test]
    fn the_largest_messages_fit_the_ipc_limit() {
        let req = Request::preview_policy("m".repeat(64), largest_rules());
        let bytes = serde_json::to_vec(&req).unwrap();
        assert!(bytes.len() < MAX_MESSAGE_BYTES, "request {}", bytes.len());
        assert_eq!(decode_request(&bytes).unwrap(), req);

        let status = PolicyAdminStatus {
            snapshot_version: u16::MAX,
            write_gate: PolicyWriteGate::Unavailable,
            gate_detail: Some("x".repeat(48)),
            source: PolicySource::ParentLocal,
            policy_status: PolicyStatus::InvalidUsingDefault,
            base_revision: u32::MAX,
            managed: Some(ManagedPolicyMeta {
                schema_version: u16::MAX,
                policy_id: "f".repeat(MAX_POLICY_ID_LEN),
                revision: u32::MAX,
                device_id: Some("d".repeat(MAX_POLICY_ID_LEN)),
                child_id: Some("c".repeat(MAX_POLICY_ID_LEN)),
                updated_at_ms: u64::MAX,
                updated_by: "DEV_ADMIN_FILE".into(),
            }),
            rules: largest_rules(),
            last_request: Some(change()),
            history: vec![change(); MAX_POLICY_HISTORY],
            computed_at_ms: u64::MAX,
        };
        let resp = Response::ok(&"m".repeat(64), Payload::PolicyAdmin(Box::new(status)));
        let bytes = resp.to_bytes();
        assert!(bytes.len() < MAX_MESSAGE_BYTES, "status {}", bytes.len());
        assert_eq!(decode_response(&bytes).unwrap(), resp);

        let preview = PolicyPreview {
            valid: true,
            error: Some("x".repeat(48)),
            error_detail: Some("x".repeat(160)),
            evaluation: Some(PolicyEvaluation {
                version: u16::MAX,
                verdict: PolicyVerdict::OutsideAllowedHours,
                usage_allowed: false,
                enforcement: PolicyEnforcement::DisplayOnly,
                day_kind: DayKind::Weekday,
                weekday: u8::MAX,
                local_minute: u16::MAX,
                limit_secs: u64::MAX,
                used_secs: u64::MAX,
                remaining_secs: u64::MAX,
                allowed_windows: Some(vec![[u16::MAX; 2]; MAX_ALLOWED_WINDOWS_PER_DAY]),
                window_ends_in_secs: Some(u64::MAX),
                next_window_in_secs: Some(u64::MAX),
                next_window_start_min: Some(u16::MAX),
                usable_now_secs: u64::MAX,
                degraded: vec!["X".repeat(MAX_RESTRICTION_CODE_LEN); MAX_POLICY_DEGRADED_CODES],
            }),
            week: Some(vec![
                DayPreview {
                    limit_secs: u32::MAX,
                    windows: Some(vec![[u16::MAX; 2]; MAX_ALLOWED_WINDOWS_PER_DAY]),
                };
                7
            ]),
            next_break_in_secs: Some(u64::MAX),
            computed_at_ms: u64::MAX,
        };
        let resp = Response::ok(&"m".repeat(64), Payload::PolicyPreview(Box::new(preview)));
        let bytes = resp.to_bytes();
        assert!(bytes.len() < MAX_MESSAGE_BYTES, "preview {}", bytes.len());
        assert_eq!(decode_response(&bytes).unwrap(), resp);
    }

    #[test]
    fn the_draft_belongs_to_preview_only_and_there_is_no_write_command() {
        let body = |v: serde_json::Value| serde_json::to_vec(&v).unwrap();
        let rules = serde_json::to_value(largest_rules()).unwrap();
        // Önizleme taslaksız geçersizdir.
        let no_draft = body(serde_json::json!({
            "protocol_version": 1, "message_id": "a", "command": "PREVIEW_POLICY", "timestamp_ms": 1
        }));
        assert_eq!(
            decode_request(&no_draft).unwrap_err().code,
            ErrorCode::InvalidMessage
        );
        // Başka hiçbir komut taslak taşıyamaz.
        for c in CommandType::ALL
            .into_iter()
            .filter(|c| !matches!(c, CommandType::PreviewPolicy | CommandType::ReportActivity))
        {
            let b = body(serde_json::json!({
                "protocol_version": 1, "message_id": "a", "command": c.as_str(),
                "timestamp_ms": 1, "policy_draft": rules
            }));
            assert_eq!(
                decode_request(&b).unwrap_err().code,
                ErrorCode::InvalidMessage,
                "{c:?}"
            );
        }
        // Bilinmeyen kural alanı reddedilir.
        let mut odd = rules.clone();
        odd["lock_now"] = true.into();
        let b = body(serde_json::json!({
            "protocol_version": 1, "message_id": "a", "command": "PREVIEW_POLICY",
            "timestamp_ms": 1, "policy_draft": odd
        }));
        assert_eq!(
            decode_request(&b).unwrap_err().code,
            ErrorCode::InvalidMessage
        );
        // Politika yazan komut yoktur.
        for name in [
            "SET_POLICY",
            "APPLY_POLICY",
            "UPDATE_POLICY",
            "PUT_POLICY",
            "SAVE_POLICY",
        ] {
            assert!(CommandType::parse(name).is_none());
            let b = body(serde_json::json!({
                "protocol_version": 1, "message_id": "a", "command": name,
                "timestamp_ms": 1, "policy_draft": rules
            }));
            assert_eq!(
                decode_request(&b).unwrap_err().code,
                ErrorCode::UnknownCommand
            );
        }
        assert_eq!(CommandType::ALL.len(), 12);
        assert_eq!(
            serde_json::to_value(PolicyWriteGate::DevAdminFile).unwrap(),
            "DEV_ADMIN_FILE"
        );
        assert_eq!(
            serde_json::to_value(PolicySource::ParentLocal).unwrap(),
            "PARENT_LOCAL"
        );
    }
}
