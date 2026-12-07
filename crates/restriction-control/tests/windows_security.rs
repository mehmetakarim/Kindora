//! P1.E.4 — gerçek Windows dosya sistemi ve güvenlik tanımlayıcıları üzerinde
//! denetim dosyası güven testleri.
//!
//! Testler yükseltilmiş (yönetici) bir süreçte çalışmalıdır: sahiplik ve DACL
//! `icacls` ile kurulur. Yükseltilmemişse testler **NOT RUN** yazıp döner;
//! `KINDORA_REQUIRE_ELEVATED=1` iken bu bir hatadır (CI böyle çalışır).
//!
//! Yalnız testin kendi oluşturduğu klasörler (`kindora-p1e4-…`) silinir.
#![cfg(windows)]

use restriction_control::security::SecurityRejection;
use restriction_control::windows::{open_validated, process_user_sid};
use restriction_control::{load, ControlRequest, FileError, CONTROL_FILE_NAME};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SetNamedSecurityInfoW, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    CheckTokenMembership, CreateRestrictedToken, CreateWellKnownSid, ImpersonateLoggedOnUser,
    RevertToSelf, WinBuiltinAdministratorsSid, DACL_SECURITY_INFORMATION, DISABLE_MAX_PRIVILEGE,
    PROTECTED_DACL_SECURITY_INFORMATION, SID_AND_ATTRIBUTES, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_IMPERSONATE, TOKEN_QUERY,
};
use windows_sys::Win32::Security::{
    GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, ACL, OWNER_SECURITY_INFORMATION,
    PSECURITY_DESCRIPTOR, PSID,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

const SYSTEM: &str = "S-1-5-18";
const ADMINS: &str = "S-1-5-32-544";
const USERS: &str = "S-1-5-32-545";
const EVERYONE: &str = "S-1-1-0";
const AUTH_USERS: &str = "S-1-5-11";

const APPLY: &str = r#"{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"apply","request_id":42,"duration_secs":300}"#;
const APPLY_REQ: ControlRequest = ControlRequest::Apply {
    request_id: 42,
    duration_secs: 300,
};

static COUNTER: AtomicU32 = AtomicU32::new(0);

fn admin_sid() -> Vec<u8> {
    let mut sid = vec![0u8; 68];
    let mut len = sid.len() as u32;
    // SAFETY: arabellek SECURITY_MAX_SID_SIZE (68) bayt.
    let ok = unsafe {
        CreateWellKnownSid(
            WinBuiltinAdministratorsSid,
            null_mut(),
            sid.as_mut_ptr().cast(),
            &mut len,
        )
    };
    assert_ne!(ok, 0, "CreateWellKnownSid");
    sid
}

fn is_elevated() -> bool {
    let mut sid = admin_sid();
    let mut member = 0;
    // SAFETY: geçerli SID; null belirteç = çağıran iş parçacığı.
    let ok = unsafe { CheckTokenMembership(null_mut(), sid.as_mut_ptr().cast(), &mut member) };
    ok != 0 && member != 0
}

fn icacls(args: &[&str]) {
    let out = Command::new("icacls").args(args).output().expect("icacls");
    assert!(
        out.status.success(),
        "icacls {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn p(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Testin kendi klasörü; düşerken yalnız bu klasör silinir.
struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    /// Yükseltilmemiş süreçte `None` (NOT RUN).
    fn new(name: &str) -> Option<Sandbox> {
        if !is_elevated() {
            if std::env::var_os("KINDORA_REQUIRE_ELEVATED").is_some() {
                panic!("{name}: yükseltilmiş süreç gerekli (KINDORA_REQUIRE_ELEVATED)");
            }
            eprintln!("NOT RUN ({name}): yükseltilmiş (yönetici) süreç gerekli");
            return None;
        }
        // Gerçek (8.3 adı ve bağlantı içermeyen) geçici klasör yolu.
        let base = fs::canonicalize(std::env::temp_dir()).unwrap();
        let base = PathBuf::from(p(&base).trim_start_matches(r"\\?\"));
        let root = base.join(format!(
            "kindora-p1e4-{}-{}-{name}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        fs::create_dir(&root).unwrap();
        Some(Sandbox { root })
    }

    /// Güvenli kurulum klasörü: sahip Administrators; SYSTEM/Administrators
    /// tam, Users ve Authenticated Users yalnız oku-çalıştır (Program Files
    /// benzeri).
    fn secure_dir(&self, name: &str) -> PathBuf {
        let dir = self.root.join(name);
        fs::create_dir(&dir).unwrap();
        secure(&dir, true);
        dir
    }

    /// Güvenli klasör + güvenli dosya.
    fn secure_install(&self, name: &str, content: &str) -> (PathBuf, PathBuf) {
        let dir = self.secure_dir(name);
        let file = write_control(&dir, content);
        (dir, file)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        // Silinebilmesi için erişimi geri ver (yalnız kendi klasörümüz).
        let _ = Command::new("icacls")
            .args([p(&self.root), "/reset", "/T", "/C", "/L", "/Q"])
            .output();
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Program Files benzeri güvenli tanımlayıcılar: sahip Administrators; SYSTEM
/// ve Administrators tam; Users ve Authenticated Users yalnız oku-çalıştır.
const DIR_SAFE: &str =
    "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;0x1200a9;;;AU)";
const FILE_SAFE: &str = "O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)(A;;0x1200a9;;;AU)";

/// Sahibi (SDDL'de varsa) ve DACL'i **birebir** verilen değere ayarlar;
/// devralma kapatılır (korumalı DACL), böylece üst klasörden hiçbir izin
/// gelmez. `icacls /inheritance:r` yerine kullanılır: sonuç belirlenimcidir.
fn set_security(path: &Path, sddl: &str) {
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let sddl_w = wide(sddl);
    let path_w = wide(p(path));
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: NUL sonlu dizge; `sd` başarıda LocalFree ile bırakılır.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_w.as_ptr(),
            1,
            &mut sd,
            null_mut(),
        )
    };
    assert_ne!(ok, 0, "SDDL: {sddl}");
    let mut owner: PSID = null_mut();
    let mut dacl: *mut ACL = null_mut();
    let (mut present, mut defaulted) = (0, 0);
    // SAFETY: `sd` yukarıda üretilen geçerli tanımlayıcı.
    unsafe {
        assert_ne!(
            GetSecurityDescriptorOwner(sd, &mut owner, &mut defaulted),
            0
        );
        assert_ne!(
            GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted),
            0
        );
    }
    assert_ne!(present, 0, "SDDL bir DACL içermeli: {sddl}");
    let mut info = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
    if !owner.is_null() {
        info |= OWNER_SECURITY_INFORMATION;
    }
    // SAFETY: işaretçiler `sd` belleğinde; `dacl` null ise NULL DACL yazılır.
    let rc = unsafe {
        SetNamedSecurityInfoW(
            path_w.as_ptr(),
            SE_FILE_OBJECT,
            info,
            owner,
            null_mut(),
            dacl,
            null_mut(),
        )
    };
    // SAFETY: ConvertString… tarafından ayrılan bellek.
    unsafe { LocalFree(sd) };
    assert_eq!(rc, 0, "SetNamedSecurityInfoW {path:?} {sddl}");
}

fn secure(path: &Path, is_dir: bool) {
    set_security(path, if is_dir { DIR_SAFE } else { FILE_SAFE });
}

fn write_control(dir: &Path, content: &str) -> PathBuf {
    let file = dir.join(CONTROL_FILE_NAME);
    fs::write(&file, content).unwrap();
    secure(&file, false);
    file
}

fn grant(path: &Path, sid: &str, rights: &str) {
    icacls(&[p(path), "/grant", &format!("*{sid}:{rights}"), "/L", "/Q"]);
}

/// Yönetici grubu yalnız-engelleme yapılmış, ayrıcalıkları atılmış belirteçle
/// taklit: standart (düşük yetkili) kullanıcının erişim denetimi.
struct LowPrivilege {
    token: HANDLE,
}

impl LowPrivilege {
    fn impersonate() -> LowPrivilege {
        let mut process: HANDLE = null_mut();
        // SAFETY: sözde süreç tanıtıcısı; `process` aşağıda kapatılır.
        let ok = unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_IMPERSONATE,
                &mut process,
            )
        };
        assert_ne!(ok, 0, "OpenProcessToken");
        let mut sid = admin_sid();
        let disable = [SID_AND_ATTRIBUTES {
            Sid: sid.as_mut_ptr().cast(),
            Attributes: 0,
        }];
        let mut token: HANDLE = null_mut();
        // SAFETY: bir SID yalnız-engelleme yapılır; ayrıcalıklar kaldırılır.
        let ok = unsafe {
            CreateRestrictedToken(
                process,
                DISABLE_MAX_PRIVILEGE,
                1,
                disable.as_ptr(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                &mut token,
            )
        };
        // SAFETY: yukarıda açılan tanıtıcı.
        unsafe { CloseHandle(process) };
        assert_ne!(ok, 0, "CreateRestrictedToken");
        // SAFETY: geçerli belirteç; düşerken RevertToSelf çağrılır.
        let ok = unsafe { ImpersonateLoggedOnUser(token) };
        assert_ne!(ok, 0, "ImpersonateLoggedOnUser");
        let low = LowPrivilege { token };
        assert!(!is_elevated(), "taklit edilen belirteç hâlâ yönetici");
        low
    }
}

impl Drop for LowPrivilege {
    fn drop(&mut self) {
        // SAFETY: bu iş parçacığındaki taklidi sonlandırır.
        unsafe {
            RevertToSelf();
            CloseHandle(self.token);
        }
    }
}

fn open_for_write(path: &Path) -> std::io::Result<fs::File> {
    fs::OpenOptions::new().write(true).open(path)
}

fn denied(r: std::io::Result<impl Sized>) -> bool {
    matches!(r, Err(ref e) if e.raw_os_error() == Some(5))
}

fn sharing_violation(r: std::io::Result<impl Sized>) -> bool {
    matches!(r, Err(ref e) if e.raw_os_error() == Some(32))
}

// ---------------------------------------------------------------- kabul

#[test]
fn safe_acl_file_is_accepted() {
    let Some(sb) = Sandbox::new("accept") else {
        return;
    };
    let dir = sb.secure_dir("install");
    // Dosya yok: güvenli klasör, istek yok.
    assert_eq!(load(&dir), Ok(None));

    write_control(&dir, APPLY);
    assert_eq!(load(&dir), Ok(Some(APPLY_REQ)));

    // Sondaki ayırıcı, ileri eğik çizgi ve harf büyüklüğü aynı klasördür.
    assert_eq!(
        load(Path::new(&format!("{}\\", p(&dir)))),
        Ok(Some(APPLY_REQ))
    );
    assert_eq!(
        load(Path::new(&p(&dir).replace('\\', "/"))),
        Ok(Some(APPLY_REQ))
    );
    assert_eq!(
        load(Path::new(&p(&dir).to_uppercase())),
        Ok(Some(APPLY_REQ))
    );

    let validated = open_validated(&dir).unwrap().unwrap();
    assert!(p(validated.path())
        .to_lowercase()
        .ends_with(&format!("install\\{CONTROL_FILE_NAME}")));

    // Güvenli dosyada geçersiz içerik: ayrıştırma hatası olarak reddedilir.
    drop(validated);
    fs::write(dir.join(CONTROL_FILE_NAME), APPLY.replace("300", "1801")).unwrap();
    assert!(matches!(load(&dir), Err(FileError::Parse(_))));
}

// ------------------------------------------- düşük yetkili belirteç

#[test]
fn low_privileged_token_cannot_modify_an_accepted_file() {
    let Some(sb) = Sandbox::new("lowpriv") else {
        return;
    };
    let (dir, file) = sb.secure_install("install", APPLY);
    assert_eq!(load(&dir), Ok(Some(APPLY_REQ)));

    {
        let _low = LowPrivilege::impersonate();
        // Gerçek erişim denetimi: yazma, ekleme, silme, yeniden adlandırma,
        // klasöre yeni dosya koyma ve dosyayı değiştirme reddedilir.
        assert!(denied(open_for_write(&file)), "yazma");
        assert!(
            denied(fs::OpenOptions::new().append(true).open(&file)),
            "ekleme"
        );
        assert!(denied(fs::remove_file(&file)), "silme");
        assert!(
            denied(fs::rename(&file, dir.join("x.json"))),
            "yeniden adlandırma"
        );
        assert!(denied(fs::write(dir.join("new.json"), b"x")), "yeni dosya");
        // Okuma serbest: düşük yetkili süreç de güvenli dosyayı doğrulayabilir.
        assert_eq!(load(&dir), Ok(Some(APPLY_REQ)));
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), APPLY);
}

#[test]
fn low_privileged_write_access_is_real_and_is_rejected() {
    let Some(sb) = Sandbox::new("lowwrite") else {
        return;
    };

    // (a) Klasör güvenli, dosya düşük yetkiliye yazılabilir.
    let (dir, file) = sb.secure_install("file-writable", APPLY);
    grant(&file, AUTH_USERS, "(M)");
    {
        let _low = LowPrivilege::impersonate();
        let mut f = open_for_write(&file).expect("düşük yetkili belirteç yazabilmeli");
        f.write_all(APPLY.replace("300", "999").as_bytes()).unwrap();
    }
    match load(&dir) {
        Err(FileError::FileInsecure(SecurityRejection::WritableBy { sid, .. })) => {
            assert_eq!(sid, AUTH_USERS)
        }
        other => panic!("{other:?}"),
    }

    // (b) Dosya güvenli, klasör düşük yetkiliye yazılabilir: dosya silinip
    // yerine yenisi konabilir.
    let (dir, file) = sb.secure_install("dir-writable", APPLY);
    grant(&dir, AUTH_USERS, "(F)");
    {
        let _low = LowPrivilege::impersonate();
        fs::remove_file(&file).expect("düşük yetkili belirteç silebilmeli");
        fs::write(&file, APPLY.replace("300", "1800")).expect("yenisini koyabilmeli");
    }
    match load(&dir) {
        Err(FileError::DirInsecure(SecurityRejection::WritableBy { sid, .. })) => {
            assert_eq!(sid, AUTH_USERS)
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn replacement_directory_made_by_a_low_privileged_user_is_rejected() {
    // Üst klasör düşük yetkiliye yazılabiliyorsa (burada testin geçici kökü),
    // güvenli klasör kenara taşınıp yerine yenisi konabilir. Üst klasörlerin
    // DACL'i değerlendirilmez; koruma, yeni klasörün ve dosyanın sahibinin
    // güvenilen bir kimlik olamamasıdır.
    let Some(sb) = Sandbox::new("replace") else {
        return;
    };
    let (dir, _file) = sb.secure_install("install", APPLY);
    let swapped = {
        let _low = LowPrivilege::impersonate();
        match fs::rename(&dir, sb.root.join("install-old")) {
            Ok(()) => {
                fs::create_dir(&dir).unwrap();
                fs::write(dir.join(CONTROL_FILE_NAME), APPLY.replace("300", "1800")).unwrap();
                true
            }
            Err(_) => false,
        }
    };
    if swapped {
        let e = load(&dir).unwrap_err();
        assert!(matches!(e, FileError::DirInsecure(_)), "{e:?}");
    } else {
        eprintln!("not: üst klasör düşük yetkiliye yazılabilir değil; değiştirme denenemedi");
        assert_eq!(load(&dir), Ok(Some(APPLY_REQ)));
    }
}

// ------------------------------------------------ geniş yazma izinleri

#[test]
fn broadly_writable_file_is_rejected() {
    let Some(sb) = Sandbox::new("broadfile") else {
        return;
    };
    let me = process_user_sid().unwrap();
    let cases: [(&str, &str); 8] = [
        (EVERYONE, "(F)"),
        (EVERYONE, "(W)"),
        (USERS, "(M)"),
        (USERS, "(WD)"),
        (AUTH_USERS, "(M)"),
        (AUTH_USERS, "(WDAC)"),
        ("S-1-5-19", "(M)"),
        (me.as_str(), "(W)"),
    ];
    for (i, (sid, rights)) in cases.iter().enumerate() {
        let (dir, file) = sb.secure_install(&format!("case{i}"), APPLY);
        assert_eq!(load(&dir), Ok(Some(APPLY_REQ)), "önce güvenli");
        grant(&file, sid, rights);
        match load(&dir) {
            Err(FileError::FileInsecure(SecurityRejection::WritableBy { sid: got, mask })) => {
                assert_eq!(&got, sid, "{rights}");
                assert_ne!(mask, 0);
            }
            other => panic!("{sid} {rights}: {other:?}"),
        }
    }
}

#[test]
fn insecure_parent_folder_is_rejected() {
    let Some(sb) = Sandbox::new("broaddir") else {
        return;
    };
    let me = process_user_sid().unwrap();
    let cases: [(&str, &str); 6] = [
        (EVERYONE, "(OI)(CI)(F)"),
        (USERS, "(OI)(CI)(M)"),
        // Yalnız "alt klasör ekle" / "dosya ekle": mevcut dosya değişmez ama
        // klasörün içeriği değiştirilebilir.
        (USERS, "(AD)"),
        (USERS, "(WD)"),
        (AUTH_USERS, "(DC)"),
        (me.as_str(), "(M)"),
    ];
    for (i, (sid, rights)) in cases.iter().enumerate() {
        let (dir, _file) = sb.secure_install(&format!("case{i}"), APPLY);
        assert_eq!(load(&dir), Ok(Some(APPLY_REQ)), "önce güvenli");
        grant(&dir, sid, rights);
        match load(&dir) {
            Err(FileError::DirInsecure(SecurityRejection::WritableBy { sid: got, .. })) => {
                assert_eq!(&got, sid, "{rights}")
            }
            other => panic!("{sid} {rights}: {other:?}"),
        }
        // Dosya olmasa da güvensiz klasör reddedilir ("istek yok" denmez).
        fs::remove_file(dir.join(CONTROL_FILE_NAME)).unwrap();
        assert!(matches!(load(&dir), Err(FileError::DirInsecure(_))));
    }

    // Devralınan (inherit-only) yazma izni klasörün kendisine uygulanmaz ama
    // içine konan dosyaya uygulanır: dosya reddedilir.
    let dir = sb.secure_dir("inherit-only");
    grant(&dir, USERS, "(OI)(IO)(M)");
    assert_eq!(load(&dir), Ok(None));
    fs::write(dir.join(CONTROL_FILE_NAME), APPLY).unwrap();
    icacls(&[
        p(&dir.join(CONTROL_FILE_NAME)),
        "/setowner",
        &format!("*{ADMINS}"),
        "/Q",
    ]);
    assert!(matches!(
        load(&dir),
        Err(FileError::FileInsecure(
            SecurityRejection::WritableBy { .. }
        ))
    ));
}

// ------------------------------------------------------------ sahiplik

#[test]
fn unexpected_ownership_is_rejected() {
    let Some(sb) = Sandbox::new("owner") else {
        return;
    };
    let me = process_user_sid().unwrap();
    assert_ne!(me, ADMINS);
    let user = format!("*{me}");

    // Dosyanın sahibi kullanıcı: DACL güvenli olsa da sahip izinleri değiştirebilir.
    let (dir, file) = sb.secure_install("file-owner", APPLY);
    icacls(&[p(&file), "/setowner", &user, "/Q"]);
    assert_eq!(
        load(&dir),
        Err(FileError::FileInsecure(SecurityRejection::UntrustedOwner {
            sid: me.clone()
        }))
    );

    // Klasörün sahibi kullanıcı.
    let (dir, _file) = sb.secure_install("dir-owner", APPLY);
    icacls(&[p(&dir), "/setowner", &user, "/Q"]);
    assert_eq!(
        load(&dir),
        Err(FileError::DirInsecure(SecurityRejection::UntrustedOwner {
            sid: me.clone()
        }))
    );

    // SYSTEM sahipliği kabul edilir.
    let (dir, file) = sb.secure_install("system-owner", APPLY);
    icacls(&[p(&file), "/setowner", &format!("*{SYSTEM}"), "/Q"]);
    icacls(&[p(&dir), "/setowner", &format!("*{SYSTEM}"), "/Q"]);
    assert_eq!(load(&dir), Ok(Some(APPLY_REQ)));
}

#[test]
fn null_dacl_is_rejected() {
    let Some(sb) = Sandbox::new("nulldacl") else {
        return;
    };
    let (dir, file) = sb.secure_install("install", APPLY);
    // NULL DACL: erişim denetimi yok, herkes tam erişir.
    set_security(&file, "D:NO_ACCESS_CONTROL");
    {
        let _low = LowPrivilege::impersonate();
        assert!(open_for_write(&file).is_ok(), "NULL DACL herkese yazdırır");
    }
    assert_eq!(
        load(&dir),
        Err(FileError::FileInsecure(SecurityRejection::NullDacl))
    );
}

// ------------------------------------------- bağlantı ve yeniden ayrıştırma

fn junction(link: &Path, target: &Path) {
    let out = Command::new("cmd")
        .args(["/C", "mklink", "/J", p(link), p(target)])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "mklink /J: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn reparse_points_and_links_are_rejected() {
    let Some(sb) = Sandbox::new("links") else {
        return;
    };
    // Saldırganın denetlediği içerik: güvenli ACL'li, geçerli bir dosya.
    let (real_dir, real_file) = sb.secure_install("real", APPLY);
    assert_eq!(load(&real_dir), Ok(Some(APPLY_REQ)));

    // (a) Dosya, başka yerdeki dosyaya sembolik bağlantı.
    let dir = sb.secure_dir("file-symlink");
    std::os::windows::fs::symlink_file(&real_file, dir.join(CONTROL_FILE_NAME)).unwrap();
    assert_eq!(load(&dir), Err(FileError::FileReparsePoint));

    // (b) Beklenen klasör bir junction.
    let link = sb.root.join("dir-junction");
    junction(&link, &real_dir);
    assert!(link.join(CONTROL_FILE_NAME).exists(), "junction çalışıyor");
    assert_eq!(load(&link), Err(FileError::DirReparsePoint));

    // (c) Beklenen klasör bir klasör sembolik bağlantısı.
    let link = sb.root.join("dir-symlink");
    std::os::windows::fs::symlink_dir(&real_dir, &link).unwrap();
    assert_eq!(load(&link), Err(FileError::DirReparsePoint));

    // (d) Üst bileşen junction: açılan klasörün gerçek yolu beklenen değil.
    let parent = sb.root.join("parent");
    fs::create_dir(&parent).unwrap();
    let nested = parent.join("install");
    fs::create_dir(&nested).unwrap();
    secure(&nested, true);
    write_control(&nested, APPLY);
    assert_eq!(load(&nested), Ok(Some(APPLY_REQ)));
    let via = sb.root.join("via-junction");
    junction(&via, &parent);
    assert_eq!(load(&via.join("install")), Err(FileError::DirPathMismatch));

    // (e) `..` ile başka klasöre çıkan yol metni.
    let dotted = PathBuf::from(format!("{}\\..\\..\\real", p(&nested)));
    assert_eq!(load(&dotted), Err(FileError::DirPathMismatch));

    // (f) Birden fazla sabit bağlantı.
    let (dir, file) = sb.secure_install("hardlink", APPLY);
    fs::hard_link(&file, sb.root.join("other-name.json")).unwrap();
    assert_eq!(load(&dir), Err(FileError::FileHardLinked { links: 2 }));

    // (g) Dosya adı bir klasör.
    let dir = sb.secure_dir("file-is-dir");
    fs::create_dir(dir.join(CONTROL_FILE_NAME)).unwrap();
    let e = load(&dir).unwrap_err();
    assert!(
        matches!(e, FileError::FileNotRegular | FileError::FileOpen { .. }),
        "{e:?}"
    );

    // (h) Dosya adı, klasöre junction.
    let dir = sb.secure_dir("file-is-junction");
    junction(&dir.join(CONTROL_FILE_NAME), &real_dir);
    let e = load(&dir).unwrap_err();
    assert!(
        matches!(e, FileError::FileReparsePoint | FileError::FileOpen { .. }),
        "{e:?}"
    );
}

// ---------------------------------------------- doğrulama sırasında değişiklik

#[test]
fn file_cannot_be_modified_or_swapped_during_validation() {
    let Some(sb) = Sandbox::new("toctou") else {
        return;
    };
    let (dir, file) = sb.secure_install("install", APPLY);
    let evil = APPLY.replace("300", "1800");

    let mut validated = open_validated(&dir).unwrap().unwrap();

    // Doğrulama ile okuma arasında (yönetici olarak bile) içerik değiştirilemez.
    assert!(sharing_violation(open_for_write(&file)), "yazma");
    assert!(sharing_violation(fs::write(&file, &evil)), "üzerine yazma");
    assert!(sharing_violation(fs::remove_file(&file)), "silme");
    assert!(
        sharing_violation(fs::rename(&file, dir.join("old.json"))),
        "yeniden adlandırma"
    );
    // Dosya başka bir dosyayla değiştirilemez.
    let staged = sb.root.join("staged.json");
    fs::write(&staged, &evil).unwrap();
    assert!(fs::rename(&staged, &file).is_err(), "yerine koyma");
    // Klasör taşınamaz / bağlantıyla değiştirilemez.
    assert!(
        fs::rename(&dir, sb.root.join("moved")).is_err(),
        "klasör taşıma"
    );
    assert!(fs::remove_dir_all(&dir).is_err(), "klasör silme");
    // Üst klasör de taşınamaz (içinde açık tanıtıcı var).
    let moved_root = sb.root.with_extension("moved");
    let moved = fs::rename(&sb.root, &moved_root);
    if moved.is_ok() {
        fs::rename(&moved_root, &sb.root).unwrap();
    }
    assert!(moved.is_err(), "üst klasör taşıma");
    // Eşzamanlı okuyucu engellenmez.
    assert_eq!(fs::read_to_string(&file).unwrap(), APPLY);

    // Okunan içerik doğrulanan içeriktir.
    assert_eq!(validated.read_request(), Ok(APPLY_REQ));
    assert_eq!(fs::read_to_string(&file).unwrap(), APPLY);
    drop(validated);

    // Tanıtıcı kapandıktan sonra yetkili yazar dosyayı değiştirebilir.
    fs::write(&file, APPLY.replace("300", "120")).unwrap();
    assert_eq!(
        load(&dir),
        Ok(Some(ControlRequest::Apply {
            request_id: 42,
            duration_secs: 120
        }))
    );
}

#[test]
fn file_open_for_writing_elsewhere_is_rejected_as_busy() {
    let Some(sb) = Sandbox::new("busy") else {
        return;
    };
    let (dir, file) = sb.secure_install("install", APPLY);
    let writer = open_for_write(&file).unwrap();
    // Yazar hâlâ açıkken içerik güvenle okunamaz: istek yok sayılır.
    assert_eq!(load(&dir), Err(FileError::FileBusy));
    drop(writer);
    assert_eq!(load(&dir), Ok(Some(APPLY_REQ)));
}

// --------------------------------------------------------- erişim hataları

#[test]
fn access_errors_are_rejected_safely() {
    let Some(sb) = Sandbox::new("errors") else {
        return;
    };

    // Klasör yok.
    let e = load(&sb.root.join("missing")).unwrap_err();
    assert!(matches!(e, FileError::DirOpen { code: 2 | 3 }), "{e:?}");

    // Beklenen klasör bir dosya.
    let not_dir = sb.root.join("plain.txt");
    fs::write(&not_dir, b"x").unwrap();
    assert_eq!(load(&not_dir), Err(FileError::DirNotDirectory));

    // Mutlak sürücü yolu olmayan girişler.
    for bad in [
        "relative\\dir",
        "",
        "\\\\server\\share\\kindora",
        "\\\\?\\C:\\Windows",
        "C:",
        "C:relative",
    ] {
        assert_eq!(
            load(Path::new(bad)),
            Err(FileError::InvalidExpectedDir),
            "{bad}"
        );
    }

    // Sınırdan büyük dosya: okunmadan reddedilir.
    let (dir, file) = sb.secure_install("large", APPLY);
    fs::write(&file, vec![b' '; 4096]).unwrap();
    assert_eq!(load(&dir), Err(FileError::FileTooLarge));
    fs::write(&file, b"").unwrap();
    assert!(matches!(load(&dir), Err(FileError::Parse(_))));

    // Dosya okunamıyor (çağıranın okuma izni yok).
    let (dir, file) = sb.secure_install("unreadable", APPLY);
    set_security(&file, "O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)");
    assert_eq!(load(&dir), Ok(Some(APPLY_REQ)), "yönetici okuyabilir");
    {
        let _low = LowPrivilege::impersonate();
        assert_eq!(load(&dir), Err(FileError::FileOpen { code: 5 }));
    }

    // Güvenlik tanımlayıcısı okunamıyor: veri okunabilir ama READ_CONTROL yok.
    let (dir, file) = sb.secure_install("no-read-control", APPLY);
    // FILE_READ_DATA | FILE_READ_EA | FILE_READ_ATTRIBUTES | SYNCHRONIZE.
    set_security(&file, "O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x100089;;;AU)");
    {
        let _low = LowPrivilege::impersonate();
        {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_READ_DATA | SYNCHRONIZE (READ_CONTROL istemeden).
            let mut f = fs::OpenOptions::new()
                .access_mode(0x0001 | 0x0010_0000)
                .open(&file)
                .expect("veri düşük yetkiliye okunabilir");
            let mut text = String::new();
            std::io::Read::read_to_string(&mut f, &mut text).unwrap();
            assert_eq!(text, APPLY);
        }
        let e = load(&dir).unwrap_err();
        assert!(
            matches!(
                e,
                FileError::FileOpen { code: 5 } | FileError::FileSecurityUnreadable { .. }
            ),
            "{e:?}"
        );
    }

    // Klasör okunamıyor.
    let (dir, _file) = sb.secure_install("dir-unreadable", APPLY);
    set_security(&dir, "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)");
    {
        let _low = LowPrivilege::impersonate();
        assert_eq!(load(&dir), Err(FileError::DirOpen { code: 5 }));
    }
}
