//! Politika isteği dosyası (`kindora-parent-policy-request.json`).
//!
//! Ebeveyn paneli kuralları bu dosyaya yazar; agent dosyayı güven
//! denetimlerinden geçirip okur. Dosya bir **istektir**: tek başına hiçbir
//! şeyi değiştirmez, geçersizse yok sayılır.

use ipc_protocol::PolicyRules;
use serde::Deserialize;

pub use ipc_protocol::{
    encode_policy_request as encode_request,
    MAX_POLICY_REQUEST_FILE_BYTES as MAX_REQUEST_FILE_BYTES,
    MAX_POLICY_REQUEST_ID as MAX_REQUEST_ID, POLICY_REQUEST_FILE_NAME as REQUEST_FILE_NAME,
    POLICY_REQUEST_FORMAT_VERSION as REQUEST_FORMAT_VERSION, POLICY_REQUEST_KIND as REQUEST_KIND,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyRequest {
    /// Tekrar koruması: yalnız son işlenen kimlikten büyük istek işlenir.
    pub request_id: u64,
    /// Panelin düzenlemeye başladığı sürüm; güncel sürümle eşleşmezse istek
    /// reddedilir (başkası arada değiştirmiş).
    pub base_revision: u32,
    pub rules: PolicyRules,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    TooLarge,
    Parse(String),
    WrongKind,
    UnsupportedFormat,
    BadRequestId,
}

impl RequestError {
    pub fn code(&self) -> &'static str {
        match self {
            RequestError::TooLarge => "request_too_large",
            RequestError::Parse(_) => "request_parse_error",
            RequestError::WrongKind => "request_wrong_kind",
            RequestError::UnsupportedFormat => "request_unsupported_format",
            RequestError::BadRequestId => "request_bad_id",
        }
    }
}

impl std::fmt::Display for RequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RequestError::Parse(e) => write!(f, "{}: {e}", self.code()),
            _ => f.write_str(self.code()),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestFile {
    kind: String,
    format_version: u64,
    request_id: u64,
    base_revision: u32,
    rules: PolicyRules,
}

pub fn parse_request(bytes: &[u8]) -> Result<PolicyRequest, RequestError> {
    if bytes.len() > MAX_REQUEST_FILE_BYTES {
        return Err(RequestError::TooLarge);
    }
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let f: RequestFile =
        serde_json::from_slice(bytes).map_err(|e| RequestError::Parse(e.to_string()))?;
    if f.kind != REQUEST_KIND {
        return Err(RequestError::WrongKind);
    }
    if f.format_version != REQUEST_FORMAT_VERSION {
        return Err(RequestError::UnsupportedFormat);
    }
    if f.request_id == 0 || f.request_id > MAX_REQUEST_ID {
        return Err(RequestError::BadRequestId);
    }
    Ok(PolicyRequest {
        request_id: f.request_id,
        base_revision: f.base_revision,
        rules: f.rules,
    })
}
