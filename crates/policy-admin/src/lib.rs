//! Kindora yerel ebeveyn politika yönetimi (P2.A, ADR-0018).
//!
//! İşletim sisteminden bağımsızdır; dosya güveni ve zamanlama `windows-agent`
//! içindedir.
//!
//! - [`request`]: politika isteği dosyasının katı ayrıştırılması.
//! - [`store`]: yönetilen politika ve değişiklik geçmişi için **ayrı** SQLite
//!   dosyası (`kindora-policy.db`). Kullanım veritabanına (`kindora.db`)
//!   dokunmaz; yeni geçiş gerektirmez.
//! - [`manager`]: bir isteğin değerlendirilmesi — tekrar koruması, sürüm
//!   karşılaştırması (eşzamanlı düzenleme), P1.F doğrulaması, atomik kayıt.
//!
//! Bu crate hiçbir yetki **vermez**: isteğin güvenilir bir kaynaktan geldiğine
//! çağıran karar verir. Kısıtlama uygulamaz; yalnız kuralları saklar.

pub mod manager;
pub mod request;
pub mod store;

pub use manager::{Decision, Manager};
pub use request::{parse_request, PolicyRequest, RequestError, REQUEST_FILE_NAME};
pub use store::{Managed, PolicyStore, StoreError, POLICY_DB_FILE_NAME};

/// Tek yetkilendirme yolu: agent klasöründeki, yalnız yöneticinin yazabildiği
/// istek dosyası (DEV kapısı). Ebeveyn kimlik doğrulaması değildir.
pub const AUTHORITY_DEV_ADMIN_FILE: &str = "DEV_ADMIN_FILE";
