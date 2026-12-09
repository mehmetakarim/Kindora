//! Helper tarafı: bağlanılan pipe sunucusunun beklenen Kindora Agent olup
//! olmadığının doğrulanması (P1.E.6B.0A, ADR-0016 §20).
//!
//! Tehdit: agent çalışmıyorken aynı oturumdaki başka bir süreç pipe adını alıp
//! sahte `RESTRICTED` yanıtı üretebilir. Karar **saf** bir işlevdir
//! ([`judge`]); işletim sistemi olguları ([`ServerFacts`]) Windows'ta
//! `windows_pipe::collect_server_facts` ile toplanır.
//!
//! Katmanlar (hepsi sağlanmalı):
//! 1. Pipe nesnesinin **sahibi** `LocalService` SID'idir. Sahip, bağlı
//!    tanıtıcının güvenlik tanımlayıcısından okunur; PID'e dayanmaz. Standart
//!    kullanıcı başka bir SID'i sahip yapamaz (`SeRestorePrivilege` gerekir).
//! 2. Servis Denetim Yöneticisi'nde (SCM) Kindora servisi **çalışıyor**, kendi
//!    sürecinde, `LocalService` hesabıyla ve beklenen yürütülebilir dosyayla
//!    kayıtlıdır. Servis kaydını yalnız yönetici değiştirebilir.
//! 3. Pipe'ın bildirdiği sunucu PID'i SCM'nin bildirdiği servis PID'idir:
//!    `LocalService` olarak çalışan **başka** bir süreç agent sayılmaz.
//!
//! Sağlanmayan: yönetici (veya SYSTEM) yetkili saldırgan servis kaydını,
//! dosyaları ve pipe sahipliğini değiştirebilir (ADR-0012).

use std::path::Path;

/// Agent servisinin SCM adı.
pub const AGENT_SERVICE_NAME: &str = "KindoraAgentDev";
/// Agent yürütülebilir dosyasının adı (helper ile aynı klasörde beklenir).
pub const AGENT_EXE_NAME: &str = "kindora-agent.exe";
/// `NT AUTHORITY\LocalService`.
pub const LOCAL_SERVICE_SID: &str = "S-1-5-19";

/// SCM'den okunan servis kaydı.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceFacts {
    pub running: bool,
    pub pid: u32,
    /// `SERVICE_WIN32_OWN_PROCESS`: PID yalnız bu servise aittir.
    pub own_process: bool,
    /// `lpServiceStartName` (ör. `NT AUTHORITY\LocalService`).
    pub account: String,
    /// `lpBinaryPathName` (komut satırı).
    pub binary_path: String,
}

/// Bir bağlantı için işletim sisteminden toplanan olgular.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerFacts {
    /// Pipe nesnesinin sahibi (SID dizesi) veya okunamama nedeni.
    pub pipe_owner_sid: Result<String, String>,
    /// `GetNamedPipeServerProcessId`.
    pub server_pid: Option<u32>,
    /// SCM kaydı veya okunamama nedeni.
    pub service: Result<ServiceFacts, String>,
}

/// Sunucunun reddedilme nedeni. Hiçbiri kısıtlama göstermez (fail-open).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    OwnerUnreadable,
    OwnerNotLocalService,
    ServiceUnavailable,
    ServiceNotRunning,
    ServiceNotOwnProcess,
    ServiceAccountMismatch,
    ServiceBinaryMismatch,
    ServerPidUnknown,
    ServerPidMismatch,
    /// Bu platformda doğrulama yok (Unix geliştirme taşıması).
    UnsupportedPlatform,
}

impl Rejection {
    pub fn as_code(self) -> &'static str {
        match self {
            Rejection::OwnerUnreadable => "owner_unreadable",
            Rejection::OwnerNotLocalService => "owner_not_local_service",
            Rejection::ServiceUnavailable => "service_unavailable",
            Rejection::ServiceNotRunning => "service_not_running",
            Rejection::ServiceNotOwnProcess => "service_not_own_process",
            Rejection::ServiceAccountMismatch => "service_account_mismatch",
            Rejection::ServiceBinaryMismatch => "service_binary_mismatch",
            Rejection::ServerPidUnknown => "server_pid_unknown",
            Rejection::ServerPidMismatch => "server_pid_mismatch",
            Rejection::UnsupportedPlatform => "unsupported_platform",
        }
    }
}

/// Servis komut satırından yürütülebilir dosya yolunu ayırır. Tırnaklıysa
/// tırnak içi; değilse ilk boşluğa kadar (boşluklu tırnaksız yol belirsizdir
/// ve eşleşmez — güvenli yön).
pub fn service_exe(binary_path: &str) -> &str {
    let s = binary_path.trim_start();
    match s.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(""),
        None => s.split_whitespace().next().unwrap_or(""),
    }
}

fn normalize(path: &str) -> String {
    path.trim()
        .trim_start_matches(r"\\?\")
        .replace('/', "\\")
        .to_lowercase()
}

fn is_local_service_account(account: &str) -> bool {
    let a = account.trim().to_lowercase();
    a == r"nt authority\localservice" || a == r"nt authority\local service"
}

/// Olgulara göre sunucunun beklenen Kindora Agent olup olmadığına karar verir.
/// `expected_exe`: helper'ın kendi klasöründeki agent dosyasının tam yolu.
pub fn judge(facts: &ServerFacts, expected_exe: &Path) -> Result<(), Rejection> {
    match &facts.pipe_owner_sid {
        Err(_) => return Err(Rejection::OwnerUnreadable),
        Ok(sid) if sid != LOCAL_SERVICE_SID => return Err(Rejection::OwnerNotLocalService),
        Ok(_) => {}
    }
    let svc = facts
        .service
        .as_ref()
        .map_err(|_| Rejection::ServiceUnavailable)?;
    if !svc.running || svc.pid == 0 {
        return Err(Rejection::ServiceNotRunning);
    }
    if !svc.own_process {
        return Err(Rejection::ServiceNotOwnProcess);
    }
    if !is_local_service_account(&svc.account) {
        return Err(Rejection::ServiceAccountMismatch);
    }
    let expected = normalize(&expected_exe.to_string_lossy());
    if expected.is_empty() || normalize(service_exe(&svc.binary_path)) != expected {
        return Err(Rejection::ServiceBinaryMismatch);
    }
    match facts.server_pid {
        None | Some(0) => Err(Rejection::ServerPidUnknown),
        Some(pid) if pid != svc.pid => Err(Rejection::ServerPidMismatch),
        Some(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const EXE: &str = r"C:\Program Files\KindoraDev\kindora-agent.exe";

    fn good() -> ServerFacts {
        ServerFacts {
            pipe_owner_sid: Ok(LOCAL_SERVICE_SID.into()),
            server_pid: Some(4321),
            service: Ok(ServiceFacts {
                running: true,
                pid: 4321,
                own_process: true,
                account: r"NT AUTHORITY\LocalService".into(),
                binary_path: format!("\"{EXE}\" service --dev-restriction"),
            }),
        }
    }

    fn verdict(f: &ServerFacts) -> Result<(), Rejection> {
        judge(f, &PathBuf::from(EXE))
    }

    fn with_service(change: impl FnOnce(&mut ServiceFacts)) -> ServerFacts {
        let mut f = good();
        change(f.service.as_mut().unwrap());
        f
    }

    #[test]
    fn the_real_service_is_accepted() {
        assert_eq!(verdict(&good()), Ok(()));
        // Büyük/küçük harf ve `/` farkı yol eşleşmesini bozmaz.
        let f = with_service(|s| {
            s.binary_path = r#""c:/program files/kindoradev/KINDORA-AGENT.EXE""#.into()
        });
        assert_eq!(verdict(&f), Ok(()));
        let f = with_service(|s| s.account = r"nt authority\local service".into());
        assert_eq!(verdict(&f), Ok(()));
    }

    #[test]
    fn a_pipe_owned_by_the_user_or_an_administrator_is_rejected() {
        for sid in [
            "S-1-5-21-1111111111-2222222222-3333333333-1001",
            "S-1-5-32-544",
            "S-1-5-18",
            "S-1-5-20",
            "",
        ] {
            let mut f = good();
            f.pipe_owner_sid = Ok(sid.into());
            assert_eq!(verdict(&f), Err(Rejection::OwnerNotLocalService), "{sid}");
        }
        let mut f = good();
        f.pipe_owner_sid = Err("5".into());
        assert_eq!(verdict(&f), Err(Rejection::OwnerUnreadable));
    }

    #[test]
    fn another_local_service_process_is_not_the_agent() {
        // Sahip LocalService, ama Kindora servisi çalışmıyor.
        let f = with_service(|s| {
            s.running = false;
            s.pid = 0;
        });
        assert_eq!(verdict(&f), Err(Rejection::ServiceNotRunning));
        // Servis çalışıyor, ama pipe'ı başka bir süreç tutuyor.
        let mut f = good();
        f.server_pid = Some(9999);
        assert_eq!(verdict(&f), Err(Rejection::ServerPidMismatch));
        let mut f = good();
        f.server_pid = None;
        assert_eq!(verdict(&f), Err(Rejection::ServerPidUnknown));
        let mut f = good();
        f.server_pid = Some(0);
        assert_eq!(verdict(&f), Err(Rejection::ServerPidUnknown));
        // Servis kaydı okunamıyor.
        let mut f = good();
        f.service = Err("OpenServiceW=1060".into());
        assert_eq!(verdict(&f), Err(Rejection::ServiceUnavailable));
    }

    #[test]
    fn a_service_record_that_is_not_ours_is_rejected() {
        let f = with_service(|s| s.own_process = false);
        assert_eq!(verdict(&f), Err(Rejection::ServiceNotOwnProcess));
        for account in [
            "LocalSystem",
            r"NT AUTHORITY\NetworkService",
            r".\child",
            "",
        ] {
            let f = with_service(|s| s.account = account.into());
            assert_eq!(
                verdict(&f),
                Err(Rejection::ServiceAccountMismatch),
                "{account}"
            );
        }
        for path in [
            r#""C:\Users\child\kindora-agent.exe" service"#,
            r#""C:\Program Files\KindoraDev\other.exe""#,
            // Tırnaksız, boşluklu yol belirsizdir.
            r"C:\Program Files\KindoraDev\kindora-agent.exe service",
            r"kindora-agent.exe",
            "",
        ] {
            let f = with_service(|s| s.binary_path = path.into());
            assert_eq!(verdict(&f), Err(Rejection::ServiceBinaryMismatch), "{path}");
        }
        // Beklenen yol bilinmiyorsa hiçbir kayıt kabul edilmez.
        assert_eq!(
            judge(&good(), &PathBuf::new()),
            Err(Rejection::ServiceBinaryMismatch)
        );
    }

    #[test]
    fn service_command_lines_are_split_conservatively() {
        assert_eq!(service_exe(r#""C:\A B\x.exe" service"#), r"C:\A B\x.exe");
        assert_eq!(service_exe(r"C:\A\x.exe service"), r"C:\A\x.exe");
        assert_eq!(service_exe(r#"  "C:\A\x.exe""#), r"C:\A\x.exe");
        assert_eq!(service_exe(""), "");
        assert_eq!(service_exe("\""), "");
    }

    #[test]
    fn every_rejection_has_a_distinct_code() {
        let all = [
            Rejection::OwnerUnreadable,
            Rejection::OwnerNotLocalService,
            Rejection::ServiceUnavailable,
            Rejection::ServiceNotRunning,
            Rejection::ServiceNotOwnProcess,
            Rejection::ServiceAccountMismatch,
            Rejection::ServiceBinaryMismatch,
            Rejection::ServerPidUnknown,
            Rejection::ServerPidMismatch,
            Rejection::UnsupportedPlatform,
        ];
        let mut codes: Vec<_> = all.iter().map(|r| r.as_code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), all.len());
    }
}
