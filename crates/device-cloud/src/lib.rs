//! Kindora cihaz kimliği ve eşleştirme (P2.B, ADR-0019) — platformdan bağımsız.
//!
//! - [`protocol`]: imzalı istek biçimi, sunucu yanıtlarının katı doğrulaması.
//! - [`store`]: **ayrı** SQLite dosyası (`kindora-cloud.db`); kullanım ve
//!   politika veritabanlarına dokunmaz.
//! - [`machine`]: eşleştirme durum makinesi. Ağ ([`Transport`]) ve anahtar
//!   deposu ([`KeyStore`]) arayüzdür; gerçekleri `windows-agent`'tadır.
//!
//! Güvenlik sınırı:
//! - Özel anahtar bu crate'e **hiç girmez**; yalnız imza istenir.
//! - Sunucu yanıtı güvenilmez girdidir: boyut, biçim ve alanlar denetlenir.
//! - Sunucudan gelen hiçbir şey politika veya kısıtlama **uygulamaz**. Atanmış
//!   politika yalnız sürüm numarası olarak kaydedilir.
//! - Eşleştirme kodu diske ve kayda yazılmaz.

pub mod machine;
pub mod protocol;
pub mod store;

pub use machine::{CloudMachine, Event};

/// Taşıma sonucu: HTTP durumu ve sınırlı gövde.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpReply {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Bağlantı kurulamadı / yanıt alınamadı. İsteğin sunucuda işlenip işlenmediği
/// **bilinmez**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offline;

pub trait Transport: Send {
    fn post(
        &self,
        action: &str,
        headers: &[(&'static str, String)],
        body: &[u8],
    ) -> Result<HttpReply, Offline>;
}

/// Anahtar deposu hatası (makine tarafından okunur kod; ayrıntı içermez).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyError(pub &'static str);

/// Cihaz anahtarları. Özel anahtar dışa aktarılmaz.
pub trait KeyStore: Send {
    /// Yeni ES256 anahtarı oluşturur; sıkıştırılmamış açık noktayı ve bundan
    /// sonra kullanılacak adı döndürür (depo, sağlayıcıyı ada ekleyebilir).
    fn create(&self, name: &str) -> Result<([u8; 65], String), KeyError>;
    fn public_key(&self, name: &str) -> Result<[u8; 65], KeyError>;
    /// `SHA-256(message)` üzerinde ECDSA; `r || s` (64 bayt).
    fn sign(&self, name: &str, message: &[u8]) -> Result<[u8; 64], KeyError>;
    /// Anahtar yoksa da başarılıdır.
    fn delete(&self, name: &str) -> Result<(), KeyError>;
}
