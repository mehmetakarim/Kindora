//! Ebeveyn kipi (P2.A, ADR-0018): `kindora-desktop --parent`.
//!
//! Güven sınırı:
//! - Okuma ve önizleme, helper'ın salt okunur tek seferlik komutlarıyla yapılır
//!   (`policy`, `policy-preview`). Masaüstü agent'a yine **doğrudan bağlanmaz**.
//! - Kaydetme IPC üzerinden **yapılmaz**: kurallar, agent'ın kurulum
//!   klasöründeki istek dosyasına yazılır. Klasöre yalnız yönetici yazabildiği
//!   için yönetici olmayan bir süreç (çocuk arayüzü dahil) kaydedemez; dosyayı
//!   yine agent doğrular ve uygular.
//! - Bu, **ebeveyn kimlik doğrulaması değildir** (hesap yöneticiyse yazabilir)
//!   ve agent'ta yalnız `--dev-parent-policy` kapısı açıkken etkilidir.
//! - Çocuk kipinde bu modülün komutları `not_parent_mode` ile reddedilir.

use ipc_protocol::{
    decode_response, encode_policy_request, ApprovalSubject, OwnershipApproval, PairingStatus,
    Payload, PolicyAdminStatus, PolicyPreview, PolicyRules, ResponseStatus,
    MAX_POLICY_REQUEST_FILE_BYTES, MAX_POLICY_REQUEST_ID, OWNERSHIP_APPROVAL_FILE_NAME,
    POLICY_REQUEST_FILE_NAME,
};
use serde::Serialize;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const PARENT_FLAG: &str = "--parent";
const HELPER_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HELPER_OUTPUT: u64 = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AppMode {
    Child,
    Parent,
}

impl AppMode {
    pub fn from_args<I: IntoIterator<Item = String>>(args: I) -> AppMode {
        if args.into_iter().skip(1).any(|a| a == PARENT_FLAG) {
            AppMode::Parent
        } else {
            AppMode::Child
        }
    }
}

/// Kaydetme isteğinin makbuzu: agent'ın sonucu bu kimlikle `GET_POLICY`
/// yanıtında görünür. Dosyanın yazılması politikanın uygulandığı anlamına gelmez.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SaveReceipt {
    pub request_id: u64,
}

/// Helper'ı tek seferlik bir komutla çalıştırır; stdout'taki yanıtı döndürür.
fn run_helper(helper: &Path, command: &str, stdin: Option<&str>) -> Result<Payload, String> {
    let mut cmd = Command::new(helper);
    cmd.arg(command)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|_| "helper_missing".to_string())?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let _ = pipe.write_all(text.as_bytes());
    }
    let mut stdout = child.stdout.take().ok_or("helper_failed")?;
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        let _ = (&mut stdout)
            .take(MAX_HELPER_OUTPUT)
            .read_to_string(&mut out);
        out
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if started.elapsed() < HELPER_TIMEOUT => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("helper_timeout".into());
            }
        }
    };
    let out = reader.join().map_err(|_| "helper_failed".to_string())?;
    // 3: agent'a bağlanılamadı; 2: kullanım / taslak hatası.
    match status.code() {
        Some(3) => return Err("agent_unreachable".into()),
        Some(2) => return Err("helper_rejected".into()),
        _ => {}
    }
    let resp = decode_response(out.trim().as_bytes()).map_err(|_| "invalid_response")?;
    if resp.status != ResponseStatus::Ok {
        return Err(match resp.error_code {
            // Eski agent bu komutları bilmez.
            Some(ipc_protocol::ErrorCode::UnknownCommand) => "agent_unsupported".into(),
            Some(ipc_protocol::ErrorCode::Unavailable) => "agent_not_ready".into(),
            _ => "agent_error".to_string(),
        });
    }
    resp.payload.ok_or_else(|| "invalid_response".to_string())
}

pub fn get_policy(helper: &Path) -> Result<PolicyAdminStatus, String> {
    match run_helper(helper, "policy", None)? {
        Payload::PolicyAdmin(s) => Ok(*s),
        _ => Err("invalid_response".into()),
    }
}

pub fn preview_policy(helper: &Path, draft: &PolicyRules) -> Result<PolicyPreview, String> {
    let text = serde_json::to_string(draft).map_err(|_| "invalid_draft")?;
    match run_helper(helper, "policy-preview", Some(&text))? {
        Payload::PolicyPreview(p) => Ok(*p),
        _ => Err("invalid_response".into()),
    }
}

/// Eşleştirme komutu (P2.B). `command` sabit alt komut adıdır.
pub fn pairing(helper: &Path, command: &'static str) -> Result<PairingStatus, String> {
    match run_helper(helper, command, None)? {
        Payload::Pairing(s) if s.validate().is_ok() => Ok(*s),
        _ => Err("invalid_response".into()),
    }
}

/// İstek dosyasını `dir` içine atomik olarak yazar (geçici dosya + yeniden
/// adlandırma). Yazma izni yoksa `write_denied` döner: panel yönetici olarak
/// çalışmıyordur. Hiçbir yetki yükseltme denenmez.
pub fn write_request(
    dir: &Path,
    request_id: u64,
    base_revision: u32,
    rules: &PolicyRules,
) -> Result<SaveReceipt, String> {
    if request_id == 0 || request_id > MAX_POLICY_REQUEST_ID {
        return Err("invalid_request_id".into());
    }
    let text = encode_policy_request(request_id, base_revision, rules);
    if text.len() > MAX_POLICY_REQUEST_FILE_BYTES {
        return Err("request_too_large".into());
    }
    replace_file(dir, POLICY_REQUEST_FILE_NAME, &text)?;
    Ok(SaveReceipt { request_id })
}

/// Cihazdaki sahiplik onayı (P2.C, ADR-0020): onay anahtarını agent klasörüne
/// yazar. Yazabilmek yönetici izni ister; anahtarı sunucu denetler. Bu işlev
/// tek başına hiçbir sahiplik vermez ve sonucu bilmez.
pub fn write_ownership_approval(
    dir: &Path,
    subject: ApprovalSubject,
    check_number: &str,
    approval_key: &str,
) -> Result<(), String> {
    let approval = OwnershipApproval::new(subject, check_number, approval_key)?;
    replace_file(dir, OWNERSHIP_APPROVAL_FILE_NAME, &approval.encode())
}

fn replace_file(dir: &Path, name: &str, text: &str) -> Result<(), String> {
    let target = dir.join(name);
    let temp = dir.join(format!("{name}.tmp-{}", std::process::id()));
    let map = |e: std::io::Error| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            "write_denied".to_string()
        } else {
            "write_failed".to_string()
        }
    };
    let result = (|| {
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, &target)
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&temp);
        return Err(map(e));
    }
    Ok(())
}

/// Helper'ın (ve agent'ın) klasörü: istek dosyasının yazılacağı yer.
pub fn request_dir(helper: &Path) -> Result<PathBuf, String> {
    helper
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "helper_missing".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn rules() -> PolicyRules {
        serde_json::from_str(
            r#"{"daily_limit_secs":7200,"weekday_limit_secs":7200,"weekend_limit_secs":10800,
                "allowed_hours":{"weekday":[["16:00","20:00"]],"weekend":[["10:00","21:00"]]},
                "break_interval_secs":2700,"break_duration_secs":600,
                "first_warning_secs":300,"final_warning_secs":60,"idle_threshold_secs":300}"#,
        )
        .unwrap()
    }

    fn temp_dir(tag: &str) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!(
            "kd-parent-{}-{}-{tag}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_mode_comes_only_from_the_explicit_flag() {
        let args = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            AppMode::from_args(args(&["kindora-desktop"])),
            AppMode::Child
        );
        assert_eq!(
            AppMode::from_args(args(&["kindora-desktop", "--parent"])),
            AppMode::Parent
        );
        // Program adı ya da benzer bir argüman ebeveyn kipini açmaz.
        assert_eq!(AppMode::from_args(args(&["--parent"])), AppMode::Child);
        assert_eq!(
            AppMode::from_args(args(&["kindora-desktop", "--parents", "parent"])),
            AppMode::Child
        );
        assert_eq!(serde_json::to_value(AppMode::Parent).unwrap(), "parent");
    }

    #[test]
    fn the_request_file_is_written_atomically_in_the_agent_format() {
        let dir = temp_dir("write");
        let receipt = write_request(&dir, 1_798_000_000_123, 4, &rules()).unwrap();
        assert_eq!(receipt.request_id, 1_798_000_000_123);
        let text = std::fs::read_to_string(dir.join(POLICY_REQUEST_FILE_NAME)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["kind"], "kindora-parent-policy-request");
        assert_eq!(v["format_version"], 1);
        assert_eq!(v["request_id"], 1_798_000_000_123u64);
        assert_eq!(v["base_revision"], 4);
        assert_eq!(
            serde_json::from_value::<PolicyRules>(v["rules"].clone()).unwrap(),
            rules()
        );
        assert_eq!(v.as_object().unwrap().len(), 5, "başka alan yok");
        // Yeni kayıt eskisinin yerine geçer; geçici dosya kalmaz.
        write_request(&dir, 1_798_000_000_124, 5, &rules()).unwrap();
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec![POLICY_REQUEST_FILE_NAME.to_owned()]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_ownership_approval_is_checked_and_written_as_one_file() {
        let dir = temp_dir("approval");
        let write =
            |key: &str| write_ownership_approval(&dir, ApprovalSubject::Pairing, "012345", key);
        assert_eq!(write("kısa").unwrap_err(), "invalid_approval_key");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        write("abcd-2345-efgh-6789").unwrap();
        let bytes = std::fs::read(dir.join(OWNERSHIP_APPROVAL_FILE_NAME)).unwrap();
        let a = OwnershipApproval::parse(&bytes).unwrap();
        assert_eq!(a.approval_key, "ABCD2345EFGH6789");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let gone = dir.join("yok");
        assert!(write_ownership_approval(
            &gone,
            ApprovalSubject::Pairing,
            "012345",
            "ABCD2345EFGH6789"
        )
        .is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn invalid_ids_and_unwritable_folders_are_refused_without_side_effects() {
        let dir = temp_dir("refuse");
        assert_eq!(
            write_request(&dir, 0, 0, &rules()).unwrap_err(),
            "invalid_request_id"
        );
        assert_eq!(
            write_request(&dir, MAX_POLICY_REQUEST_ID + 1, 0, &rules()).unwrap_err(),
            "invalid_request_id"
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        // Klasör yok: yazılamaz, hata kodu döner (panik yok).
        let missing = dir.join("nope");
        assert_eq!(
            write_request(&missing, 5, 0, &rules()).unwrap_err(),
            "write_failed"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = temp_dir("locked");
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
            assert_eq!(
                write_request(&locked, 5, 0, &rules()).unwrap_err(),
                "write_denied"
            );
            assert_eq!(std::fs::read_dir(&locked).unwrap().count(), 0);
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
            let _ = std::fs::remove_dir_all(locked);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_helper_is_reported_as_a_code() {
        let nowhere = Path::new("/definitely/not/here/kindora-helper");
        assert_eq!(get_policy(nowhere).unwrap_err(), "helper_missing");
        assert_eq!(
            preview_policy(nowhere, &rules()).unwrap_err(),
            "helper_missing"
        );
        assert_eq!(
            request_dir(Path::new("kindora-helper")).unwrap(),
            PathBuf::new()
        );
    }
}
