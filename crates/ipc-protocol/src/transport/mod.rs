//! Yerel taşıma katmanı.
//!
//! - Windows (hedef): erişim listesi kısıtlanmış named pipe — [`windows_pipe`].
//! - Unix (yalnız geliştirme/test): sahibine özel dizinde Unix domain socket —
//!   [`unix_dev`]. Üretim taşıması değildir.
//!
//! Eş kimliği ([`PeerIdentity`]) her zaman **işletim sisteminden** alınır;
//! mesaj içindeki hiçbir alan kimlik olarak kullanılmaz.

use std::path::PathBuf;

/// İşletim sisteminin bildirdiği bağlanan süreç kimliği. Alınamayan alanlar `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeerIdentity {
    pub pid: Option<u32>,
    /// Unix kullanıcı kimliği (yalnız Unix geliştirme taşıması).
    pub uid: Option<u32>,
    /// Windows oturum kimliği (Session 0 = servisler).
    pub session_id: Option<u32>,
    /// İstemci sürecin çalıştırılabilir dosya yolu.
    pub exe_path: Option<PathBuf>,
    /// Kimlik alanları alınamadığında işletim sistemi hata kodları
    /// (ör. `OpenProcess=5`). Yalnız kayıt/teşhis içindir; yetki kararı vermez.
    pub diagnostics: Vec<String>,
}

/// Bağlanan sürecin Windows hesabının türü (P2.C, ADR-0020). İşletim
/// sisteminden okunur; mesaj alanlarından gelmez.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccountKind {
    /// Yönetici grubunda olmayan hesap.
    Standard,
    /// Yönetici grubunda (UAC ile kısıtlanmış olsa da).
    Administrator,
    /// Yalnız Unix geliştirme taşıması.
    Dev,
    /// Okunamadı. Standart **sayılmaz**.
    #[default]
    Unknown,
}

impl AccountKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AccountKind::Standard => "standard",
            AccountKind::Administrator => "administrator",
            AccountKind::Dev => "dev",
            AccountKind::Unknown => "unknown",
        }
    }
}

/// Taşıma, eşin hesap türünü bildirir. Windows'ta yalnız istemciden veri
/// okunduktan **sonra** çağrılabilir.
pub trait PeerAccount {
    fn account_kind(&self) -> AccountKind;
}

#[cfg(unix)]
impl PeerAccount for std::os::unix::net::UnixStream {
    fn account_kind(&self) -> AccountKind {
        AccountKind::Dev
    }
}

pub mod server_identity;

#[cfg(unix)]
pub mod unix_dev;

#[cfg(windows)]
pub mod windows_pipe;
