//! Windows: denetim dosyasına güvenin gerçek dosya sistemi üzerinde doğrulanması.
//!
//! Bütün denetimler **açık tanıtıcılar** üzerinde yapılır; yol metni yalnız
//! açmak için kullanılır ve açılan nesnenin gerçek yolu ayrıca doğrulanır:
//!
//! 1. Klasör, son bileşen izlenmeden (`FILE_FLAG_OPEN_REPARSE_POINT`) ve
//!    silme/yeniden adlandırma paylaşımı **verilmeden** açılır. Tanıtıcı açık
//!    kaldıkça klasör (ve üst klasörleri) yeniden adlandırılamaz, silinemez.
//! 2. Klasör gerçekten klasör olmalı, yeniden ayrıştırma noktası olmamalı ve
//!    `GetFinalPathNameByHandleW` sonucu beklenen yola eşit olmalıdır (üst
//!    bileşenlerdeki junction / sembolik bağlantı / 8.3 adı burada yakalanır).
//! 3. Klasörün sahibi ve DACL'i tanıtıcıdan okunur ([`crate::security`]).
//! 4. Dosya, bağlantı izlenmeden ve **yalnız okuma paylaşımıyla** açılır:
//!    başka bir süreç dosyayı yazmak için açmışsa açılış başarısız olur;
//!    tanıtıcı açık kaldıkça kimse yazamaz, silemez, yeniden adlandıramaz.
//! 5. Dosya olağan dosya olmalı (klasör / yeniden ayrıştırma noktası değil),
//!    tek sabit bağlantılı, sınırdan küçük olmalı ve gerçek yolu doğrulanan
//!    klasörün içindeki beklenen ad olmalıdır.
//! 6. Dosyanın sahibi ve DACL'i tanıtıcıdan okunur.
//! 7. İçerik **aynı tanıtıcıdan** okunur ve ayrıştırılır.
//!
//! Güvenlik tanımlayıcısı okunamıyorsa sonuç reddir.
//!
//! Sınırlar: `SeBackupPrivilege` / `SeRestorePrivilege` / `SeTakeOwnership`
//! gibi ayrıcalıklar ve yönetici hesapları DACL'i aşar (ADR-0012); üst
//! klasörlerin DACL'i ayrıca değerlendirilmez (gerçek yol eşitliği ve açık
//! tanıtıcı kilidi kullanılır).

use crate::file::FileError;
use crate::request::{self, ControlRequest, CONTROL_FILE_NAME, MAX_CONTROL_FILE_BYTES};
use crate::security::{self, Ace, SecurityDescription, ACE_ALLOW, ACE_DENY};
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_FILE_NOT_FOUND, ERROR_INVALID_ACL, ERROR_INVALID_OWNER,
    ERROR_INVALID_SID, ERROR_SHARING_VIOLATION, HANDLE,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, GetSecurityInfo, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    AclSizeInformation, GetAce, GetAclInformation, GetTokenInformation, IsValidSid, TokenUser,
    ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, ACL_SIZE_INFORMATION, DACL_SECURITY_INFORMATION,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, GetFinalPathNameByHandleW, BY_HANDLE_FILE_INFORMATION,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, READ_CONTROL, SYNCHRONIZE,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// Güven denetimlerinden geçmiş, hâlâ açık tutulan denetim dosyası.
///
/// Değer yaşadığı sürece dosya ve klasör tanıtıcıları açıktır; dosya başka
/// süreçlerce değiştirilemez, silinemez veya yeniden adlandırılamaz.
#[derive(Debug)]
pub struct ValidatedControlFile {
    // Sıra önemli değil; ikisi de değer düşene kadar açık kalır.
    _dir: File,
    file: File,
    path: PathBuf,
}

impl ValidatedControlFile {
    /// Doğrulanan dosyanın gerçek yolu.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// İçeriği **doğrulanan tanıtıcıdan** okuyup ayrıştırır.
    pub fn read_request(&mut self) -> Result<ControlRequest, FileError> {
        let bytes = self.read_bytes(MAX_CONTROL_FILE_BYTES)?;
        request::parse(&bytes).map_err(FileError::Parse)
    }

    /// İçeriği **doğrulanan tanıtıcıdan** okur (en çok `max_bytes`).
    pub fn read_bytes(&mut self, max_bytes: usize) -> Result<Vec<u8>, FileError> {
        let mut bytes = Vec::with_capacity(max_bytes + 1);
        (&self.file)
            .take(max_bytes as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| FileError::ReadFailed { code: os_code(&e) })?;
        if bytes.len() > max_bytes {
            return Err(FileError::FileTooLarge);
        }
        Ok(bytes)
    }
}

fn os_code(e: &std::io::Error) -> u32 {
    e.raw_os_error().map_or(0, |c| c as u32)
}

/// `C:\…` biçiminde mutlak sürücü yolu; sondaki ayırıcılar atılır.
fn normalize_expected(dir: &Path) -> Result<String, FileError> {
    let text = dir.to_str().ok_or(FileError::InvalidExpectedDir)?;
    let text = text.replace('/', "\\");
    let b = text.as_bytes();
    let drive_path = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    if !drive_path || text.contains('\0') {
        return Err(FileError::InvalidExpectedDir);
    }
    let mut text = text;
    while text.len() > 3 && text.ends_with('\\') {
        text.pop();
    }
    Ok(text)
}

fn same_path(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Açık tanıtıcının gerçek (bağlantıları çözülmüş) DOS yolu, `\\?\` öneki
/// olmadan. Sürücü yolu değilse (`UNC` vb.) `None`.
fn final_path(handle: HANDLE) -> Result<Option<String>, u32> {
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: `buf` yazılabilir ve uzunluğu doğru bildiriliyor.
        let n = unsafe { GetFinalPathNameByHandleW(handle, buf.as_mut_ptr(), buf.len() as u32, 0) };
        if n == 0 {
            return Err(last_error());
        }
        if (n as usize) < buf.len() {
            buf.truncate(n as usize);
            break;
        }
        buf.resize(n as usize + 1, 0);
    }
    let Ok(text) = String::from_utf16(&buf) else {
        return Ok(None);
    };
    let Some(rest) = text.strip_prefix(r"\\?\") else {
        return Ok(None);
    };
    let b = rest.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' {
        Ok(Some(rest.to_string()))
    } else {
        Ok(None)
    }
}

fn last_error() -> u32 {
    std::io::Error::last_os_error()
        .raw_os_error()
        .map_or(0, |c| c as u32)
}

fn file_information(handle: HANDLE) -> Result<BY_HANDLE_FILE_INFORMATION, u32> {
    // SAFETY: sıfırlanmış düz veri yapısı; işlev başarılıysa doldurur.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `handle` çağıranın açık tuttuğu geçerli bir tanıtıcıdır.
    if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
        return Err(last_error());
    }
    Ok(info)
}

fn sid_to_string(sid: PSID) -> Result<String, u32> {
    // SAFETY: `sid` çağıranca sağlanan, tanımlayıcı belleği içindeki işaretçi.
    if sid.is_null() || unsafe { IsValidSid(sid) } == 0 {
        return Err(ERROR_INVALID_SID);
    }
    let mut text: *mut u16 = null_mut();
    // SAFETY: başarıda `text` LocalAlloc ile ayrılmış, NUL sonlu dizgedir.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 || text.is_null() {
        return Err(last_error());
    }
    // SAFETY: NUL sonlandırıcıya kadar okunur, ardından serbest bırakılır.
    let s = unsafe {
        let mut len = 0usize;
        while *text.add(len) != 0 {
            len += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
        LocalFree(text.cast());
        s
    };
    Ok(s)
}

/// Açık dosya/klasör tanıtıcısının sahibini ve DACL'ini okur.
///
/// Tanıtıcı `READ_CONTROL` ile açılmış olmalıdır. Hata: Win32 hata kodu.
pub fn security_of(file: &File) -> Result<SecurityDescription, u32> {
    read_security(file.as_raw_handle() as HANDLE)
}

fn read_security(handle: HANDLE) -> Result<SecurityDescription, u32> {
    let mut owner: PSID = null_mut();
    let mut dacl: *mut ACL = null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: çıkış işaretçileri geçerli; `sd` başarıda LocalFree ile bırakılır.
    let rc = unsafe {
        GetSecurityInfo(
            handle,
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut sd,
        )
    };
    if rc != 0 {
        return Err(rc);
    }
    struct FreeSd(PSECURITY_DESCRIPTOR);
    impl Drop for FreeSd {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: GetSecurityInfo'nun ayırdığı bellek.
                unsafe { LocalFree(self.0) };
            }
        }
    }
    let _free = FreeSd(sd);

    if owner.is_null() {
        return Err(ERROR_INVALID_OWNER);
    }
    let owner = sid_to_string(owner)?;
    if dacl.is_null() {
        return Ok(SecurityDescription { owner, dacl: None });
    }

    let mut size = ACL_SIZE_INFORMATION::default();
    // SAFETY: `dacl` tanımlayıcı belleğinde; `size` doğru boyutta.
    let ok = unsafe {
        GetAclInformation(
            dacl,
            (&mut size as *mut ACL_SIZE_INFORMATION).cast(),
            std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32,
            AclSizeInformation,
        )
    };
    if ok == 0 {
        return Err(last_error());
    }
    let mut aces = Vec::with_capacity(size.AceCount as usize);
    for index in 0..size.AceCount {
        let mut raw: *mut core::ffi::c_void = null_mut();
        // SAFETY: `index` ACE sayısının içinde.
        if unsafe { GetAce(dacl, index, &mut raw) } == 0 || raw.is_null() {
            return Err(last_error());
        }
        // SAFETY: her ACE bir ACE_HEADER ile başlar.
        let header = unsafe { *(raw as *const ACE_HEADER) };
        if header.AceType != ACE_ALLOW && header.AceType != ACE_DENY {
            // Türü tanınmayan ACE: maske/SID yorumlanmaz; değerlendirme reddeder.
            aces.push(Ace {
                ace_type: header.AceType,
                flags: header.AceFlags,
                mask: 0,
                sid: String::new(),
            });
            continue;
        }
        // İzin/engelleme ACE'si: başlık + maske + en az 8 baytlık SID.
        if (header.AceSize as usize) < std::mem::size_of::<ACCESS_ALLOWED_ACE>() + 4 {
            return Err(ERROR_INVALID_ACL);
        }
        let ace = raw as *const ACCESS_ALLOWED_ACE;
        // SAFETY: boyut yukarıda denetlendi; SID, SidStart alanında başlar.
        let (mask, sid) = unsafe { ((*ace).Mask, std::ptr::addr_of!((*ace).SidStart) as PSID) };
        aces.push(Ace {
            ace_type: header.AceType,
            flags: header.AceFlags,
            mask,
            sid: sid_to_string(sid)?,
        });
    }
    Ok(SecurityDescription {
        owner,
        dacl: Some(aces),
    })
}

/// Bu sürecin (veya taklit edilen iş parçacığının değil, sürecin) kullanıcı
/// SID'i. Tanılama ve testler içindir; güven kararında kullanılmaz.
pub fn process_user_sid() -> Result<String, u32> {
    let mut token: HANDLE = null_mut();
    // SAFETY: sözde tanıtıcı; `token` başarıda kapatılır.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(last_error());
    }
    let mut buf = vec![0u8; 256];
    let mut len = 0u32;
    // SAFETY: `buf` yazılabilir; uzunluk doğru.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            &mut len,
        )
    };
    let err = last_error();
    // SAFETY: yukarıda açılan tanıtıcı.
    unsafe { CloseHandle(token) };
    if ok == 0 {
        return Err(err);
    }
    // SAFETY: başarıda arabellek bir TOKEN_USER ile başlar (hizalama: Vec<u8>
    // en az 1; okuma hizasız yapılır).
    let user = unsafe { std::ptr::read_unaligned(buf.as_ptr() as *const TOKEN_USER) };
    sid_to_string(user.User.Sid)
}

/// Klasörü ve dosyayı güven denetimlerinden geçirir; dosya yoksa `Ok(None)`.
///
/// Dönen değer tanıtıcıları açık tutar; içerik [`ValidatedControlFile::read_request`]
/// ile aynı tanıtıcıdan okunur.
pub fn open_validated(expected_dir: &Path) -> Result<Option<ValidatedControlFile>, FileError> {
    open_validated_named(expected_dir, CONTROL_FILE_NAME, MAX_CONTROL_FILE_BYTES)
}

/// [`open_validated`] ile **aynı** güven denetimleri, adı verilen dosya için
/// (P2.A politika isteği dosyası). `file_name` yol ayırıcı içeremez.
pub fn open_validated_named(
    expected_dir: &Path,
    file_name: &str,
    max_bytes: usize,
) -> Result<Option<ValidatedControlFile>, FileError> {
    if file_name.is_empty() || file_name.contains(['\\', '/', ':', '\0']) {
        return Err(FileError::InvalidExpectedDir);
    }
    let expected = normalize_expected(expected_dir)?;

    // 1) Klasör: son bileşen izlenmez; silme paylaşımı verilmez.
    let dir = OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES | SYNCHRONIZE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&expected)
        .map_err(|e| FileError::DirOpen { code: os_code(&e) })?;
    let dir_handle = dir.as_raw_handle() as HANDLE;
    let info = file_information(dir_handle).map_err(|code| FileError::DirOpen { code })?;
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(FileError::DirReparsePoint);
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return Err(FileError::DirNotDirectory);
    }
    // 2) Gerçek yol beklenen yol olmalı.
    let dir_final = match final_path(dir_handle) {
        Ok(Some(p)) => p,
        Ok(None) => return Err(FileError::DirPathMismatch),
        Err(code) => return Err(FileError::DirOpen { code }),
    };
    if !same_path(&dir_final, &expected) {
        return Err(FileError::DirPathMismatch);
    }
    // 3) Klasör sahibi ve DACL'i.
    let desc =
        read_security(dir_handle).map_err(|code| FileError::DirSecurityUnreadable { code })?;
    security::evaluate(&desc).map_err(FileError::DirInsecure)?;

    // 4) Dosya: bağlantı izlenmez; yalnız okuma paylaşımı.
    let path = format!("{dir_final}\\{file_name}");
    let file = match OpenOptions::new()
        .access_mode(FILE_GENERIC_READ)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&path)
    {
        Ok(f) => f,
        Err(e) => {
            return match os_code(&e) {
                ERROR_FILE_NOT_FOUND => Ok(None),
                ERROR_SHARING_VIOLATION => Err(FileError::FileBusy),
                code => Err(FileError::FileOpen { code }),
            }
        }
    };
    let handle = file.as_raw_handle() as HANDLE;
    // 5) Olağan, tek bağlantılı, küçük dosya; gerçek yolu klasörün içinde.
    let info = file_information(handle).map_err(|code| FileError::FileOpen { code })?;
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(FileError::FileReparsePoint);
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
        return Err(FileError::FileNotRegular);
    }
    if info.nNumberOfLinks != 1 {
        return Err(FileError::FileHardLinked {
            links: info.nNumberOfLinks,
        });
    }
    if info.nFileSizeHigh != 0 || info.nFileSizeLow as usize > max_bytes {
        return Err(FileError::FileTooLarge);
    }
    match final_path(handle) {
        Ok(Some(p)) if same_path(&p, &path) => {}
        Ok(_) => return Err(FileError::FilePathMismatch),
        Err(code) => return Err(FileError::FileOpen { code }),
    }
    // 6) Dosya sahibi ve DACL'i.
    let desc = read_security(handle).map_err(|code| FileError::FileSecurityUnreadable { code })?;
    security::evaluate(&desc).map_err(FileError::FileInsecure)?;

    Ok(Some(ValidatedControlFile {
        _dir: dir,
        file,
        path: PathBuf::from(path),
    }))
}
