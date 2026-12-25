//! Denetim dosyasına güvenin hata türleri ve platformdan bağımsız giriş.
//!
//! Her hata **reddetmedir**: çağıran isteği yok sayar ve mevcut durumu
//! değiştirmez. Hiçbir hata kısıtlama başlatmaz.

use crate::request::{ControlError, ControlRequest};
use crate::security::SecurityRejection;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileError {
    /// Bu platformda dosya güveni doğrulanamaz (Windows dışı).
    Unsupported,
    /// Beklenen klasör mutlak bir sürücü yolu değil (`C:\…`).
    InvalidExpectedDir,
    /// Klasör açılamadı (yok, erişim reddedildi, …).
    DirOpen {
        code: u32,
    },
    DirNotDirectory,
    /// Klasör bir yeniden ayrıştırma noktası (junction / sembolik bağlantı).
    DirReparsePoint,
    /// Açılan klasörün gerçek yolu beklenen yol değil.
    DirPathMismatch,
    DirSecurityUnreadable {
        code: u32,
    },
    DirInsecure(SecurityRejection),
    /// Dosya açılamadı (erişim reddedildi, …). "Yok" hata değildir.
    FileOpen {
        code: u32,
    },
    /// Dosya başka bir süreçte yazma/silme için açık (paylaşım ihlali).
    FileBusy,
    FileNotRegular,
    /// Dosya bir yeniden ayrıştırma noktası (sembolik bağlantı).
    FileReparsePoint,
    /// Dosyanın birden fazla sabit bağlantısı var.
    FileHardLinked {
        links: u32,
    },
    FileTooLarge,
    /// Açılan dosyanın gerçek yolu doğrulanan klasörün içinde değil.
    FilePathMismatch,
    FileSecurityUnreadable {
        code: u32,
    },
    FileInsecure(SecurityRejection),
    ReadFailed {
        code: u32,
    },
    Parse(ControlError),
}

impl FileError {
    pub fn code(&self) -> &'static str {
        match self {
            FileError::Unsupported => "unsupported_platform",
            FileError::InvalidExpectedDir => "invalid_expected_dir",
            FileError::DirOpen { .. } => "dir_open_failed",
            FileError::DirNotDirectory => "dir_not_directory",
            FileError::DirReparsePoint => "dir_reparse_point",
            FileError::DirPathMismatch => "dir_path_mismatch",
            FileError::DirSecurityUnreadable { .. } => "dir_security_unreadable",
            FileError::DirInsecure(_) => "dir_insecure",
            FileError::FileOpen { .. } => "file_open_failed",
            FileError::FileBusy => "file_busy",
            FileError::FileNotRegular => "file_not_regular",
            FileError::FileReparsePoint => "file_reparse_point",
            FileError::FileHardLinked { .. } => "file_hard_linked",
            FileError::FileTooLarge => "file_too_large",
            FileError::FilePathMismatch => "file_path_mismatch",
            FileError::FileSecurityUnreadable { .. } => "file_security_unreadable",
            FileError::FileInsecure(_) => "file_insecure",
            FileError::ReadFailed { .. } => "read_failed",
            FileError::Parse(_) => "parse_error",
        }
    }
}

impl std::fmt::Display for FileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FileError::DirOpen { code }
            | FileError::DirSecurityUnreadable { code }
            | FileError::FileOpen { code }
            | FileError::FileSecurityUnreadable { code }
            | FileError::ReadFailed { code } => write!(f, "{}: os_error={code}", self.code()),
            FileError::DirInsecure(r) | FileError::FileInsecure(r) => {
                write!(f, "{}: {r}", self.code())
            }
            FileError::FileHardLinked { links } => write!(f, "{}: links={links}", self.code()),
            FileError::Parse(e) => write!(f, "{}: {e}", self.code()),
            _ => f.write_str(self.code()),
        }
    }
}

impl std::error::Error for FileError {}

/// `expected_dir` içindeki denetim dosyasını güven denetimlerinden geçirip
/// ayrıştırır.
///
/// - `Ok(None)`: klasör güvenli, dosya yok (istek yok).
/// - `Ok(Some(_))`: klasör ve dosya güvenli, içerik geçerli.
/// - `Err(_)`: reddedildi; istek yok sayılmalıdır.
///
/// `expected_dir` çağıranın **kendi bildiği** yetkili kurulum klasörüdür
/// (agent için kendi çalıştırılabilir dosyasının klasörü); dosyadan, ortam
/// değişkeninden veya IPC'den alınmaz.
pub fn load(expected_dir: &Path) -> Result<Option<ControlRequest>, FileError> {
    #[cfg(windows)]
    {
        match crate::windows::open_validated(expected_dir)? {
            Some(mut file) => file.read_request().map(Some),
            None => Ok(None),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = expected_dir;
        Err(FileError::Unsupported)
    }
}

/// `expected_dir` içindeki `file_name` dosyasını [`load`] ile **aynı** güven
/// denetimlerinden geçirip ham içeriğini döndürür (P2.A politika isteği).
///
/// - `Ok(None)`: klasör güvenli, dosya yok.
/// - `Err(_)`: reddedildi; içerik kullanılmamalıdır.
pub fn load_bytes(
    expected_dir: &Path,
    file_name: &str,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>, FileError> {
    #[cfg(windows)]
    {
        match crate::windows::open_validated_named(expected_dir, file_name, max_bytes)? {
            Some(mut file) => file.read_bytes(max_bytes).map(Some),
            None => Ok(None),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (expected_dir, file_name, max_bytes);
        Err(FileError::Unsupported)
    }
}
