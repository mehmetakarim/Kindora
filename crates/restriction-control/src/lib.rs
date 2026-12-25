//! Kindora DEV kısıtlama denetim dosyası (P1.E.4, ADR-0016).
//!
//! Bu crate yalnız şunları sağlar:
//!
//! - [`request`]: `kindora-dev-restriction.json` içeriğinin katı ayrıştırılması
//!   (saf, platformdan bağımsız).
//! - [`security`]: sahip ve DACL değerlendirme kuralları (saf).
//! - [`file`]: dosya güveni hata türleri ve [`file::load`] girişi.
//! - `windows` (yalnız Windows): gerçek güvenlik tanımlayıcısının **açık
//!   tanıtıcı üzerinden** okunması, yeniden ayrıştırma noktası / bağlantı
//!   denetimi ve doğrulanan tanıtıcıdan okuma.
//!
//! **Kapsam dışı (bilinçli):** dosyayı izleyen döngü yoktur, agent bu crate'i
//! kullanmaz, hiçbir şey kısıtlamayı kendiliğinden başlatmaz, IPC komutu veya
//! ekran yoktur. Doğrulanmış bir isteğin durum makinesine verilmesi yalnız
//! testlerde gösterilir; agent entegrasyonu P1.E.5'tir.
//!
//! # Güvenlik sınırı
//!
//! Dosya, yalnız SYSTEM / Administrators / TrustedInstaller tarafından
//! değiştirilebilen bir klasörde ve dosyada bulunuyorsa kabul edilir. Bu,
//! **standart (yönetici olmayan) bir hesabın** istek üretmesini engeller.
//! Hesap yöneticiyse (ADR-0012) dosyayı yazabilir, ACL'i değiştirebilir veya
//! servisi durdurabilir: bu koruma yönetici bir çocuğu **engellemez**.

pub mod file;
pub mod request;
pub mod security;

#[cfg(windows)]
pub mod windows;

pub use file::{load, load_bytes, FileError};
pub use request::{
    parse, ControlError, ControlRequest, CONTROL_FILE_NAME, CONTROL_FORMAT_VERSION, CONTROL_KIND,
    MAX_CONTROL_FILE_BYTES,
};
pub use security::{evaluate, Ace, SecurityDescription, SecurityRejection};
