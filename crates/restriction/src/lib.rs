//! Kindora kullanım kısıtlamasının platformdan bağımsız çekirdeği (P1.E.2,
//! ADR-0016).
//!
//! Bu crate yalnız **kısıtlama durumunu** ve **zaman kurallarını** tanımlar.
//! Ekran, Windows API'si, SQLite, IPC ve DEV denetim dosyası burada yoktur;
//! hiçbir şey kısıtlamayı kendiliğinden başlatmaz. Zaman dışarıdan
//! [`TimeSample`] / [`TimeSource`] olarak verilir, böylece bütün kurallar
//! benzetimli saatle test edilir — **bu testler Windows kabulü değildir**.
//!
//! - [`types`]: politika, nedenler, durum, olaylar, geçiş sonucu.
//! - [`machine`]: [`RestrictionMachine`] — uygula, ilerlet, serbest bırak,
//!   kayıttan yükle.
//! - [`persist`]: kalıcı kayıt biçimi (JSON) ve katı çözümleme.
//!
//! # Zaman modeli ve garantiler
//!
//! Koşulsuz (yalnız çağıranın verdiği [`ClockEpoch`] ve monoton saat doğruysa):
//!
//! - Bir uygulama en çok [`MAX_DURATION_SECS`] ister; daha uzunu reddedilir.
//! - `hard_deadline` uygulandığı anda hesaplanır ve **hiçbir geçişte artmaz**.
//! - Kısıtlamanın geçerli sayıldığı toplam süre (aynı çalışma döneminde
//!   monoton saatle, dönem değişiminde duvar saatiyle düşülen) istenen süreyi
//!   aşamaz. Tekrarlanan istek süreyi uzatmaz.
//! - Zaman kanıtı eksik, tutarsız veya şüpheliyse sonuç `Free`'dir.
//!
//! Varsayıma bağlı:
//!
//! - "Gerçek zamanda en geç `uygulama + istenen süre`" garantisi, çalışma
//!   dönemi değişirken (yeniden başlatma) duvar saatinin **son gözlenen
//!   değerin gerisine alınmadığı ama gerçek zamandan geride bırakıldığı** bir
//!   müdahale olmadığını varsayar. Duvar saati tek başına kapalı kalınan süreyi
//!   kanıtlayamaz. Böyle bir müdahalede bile kalan süre, kayıttaki kalan
//!   bütçeyi aşamaz. Bu varsayım **kabul edilmedi** (ADR-0016 §14): varsayılan
//!   politikada [`RestrictionPolicy::resume_across_epoch`] kapalıdır ve dönem
//!   değişince kısıtlama her zaman kalkar. Dönemler arası devam yalnız açıkça
//!   seçilen politikayla mümkündür.

pub mod machine;
pub mod persist;
pub mod types;

pub use machine::RestrictionMachine;
pub use persist::{PersistedRestriction, PersistedState, STATE_VERSION};
pub use types::*;
