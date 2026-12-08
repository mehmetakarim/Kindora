//! Kısıtlama durumunun SQLite kalıcılık adaptörü (P1.E.3, ADR-0016 §6 ve §14).
//!
//! Kısıtlama çekirdeği ([`restriction`]) SQLite'ı bilmez; bu crate onun kalıcı
//! kaydını mevcut Kindora veritabanında saklar.
//!
//! **Bu adaptör henüz agent tarafından kullanılmıyor.** Agent'ın deposu
//! (`screen-time`) şema v1'de kalır; gerçek cihazdaki veritabanı bu aşamada
//! v2'ye yükseltilmez ve hiçbir kısıtlama etkinleşmez.
//!
//! - [`RestrictionStore`]: `schema_version`, `migrate`, `load`, `save`, `clear`.
//! - [`PersistedMachine`]: durum makinesini depoyla birlikte yürütür ve
//!   kalıcılık hatalarında güvenli yönde davranır.
//! - [`integrity`]: içerik dökümü ve karması (testler ve CI için).
//!
//! # Şema v2
//!
//! v1 → v2 geçişi tek transaction'dır ve yalnız [`RESTRICTION_TABLE`] tablosunu
//! ekler; v1 tablolarına dokunmaz. `PRAGMA user_version` aynı transaction
//! içinde 2 yapılır; herhangi bir hata her şeyi geri alır. v2 → v1 geçişi
//! yoktur.
//!
//! # Güvenli hata davranışı
//!
//! - Yüklenen kayıt her zaman çekirdek tarafından yeniden doğrulanır; bozuk,
//!   eksik, tutarsız veya sürümü bilinmeyen kayıt kısıtlama **üretemez**.
//! - Yeni dönemde (her agent süreci) yüklenen etkin kayıt `epoch_changed` ile
//!   serbest bırakılır; kayıt silinemese bile sonraki her yükleme aynı sonucu
//!   verir. Kalıcılık hatası eski etkin durumu geri getiremez.
//! - Kısıtlama uygulanırken kayıt yazılamazsa kısıtlama hemen kaldırılır
//!   (`storage_recovered`): kalıcı olmayan kısıtlama sürdürülmez.
//! - Serbest bırakma yazılamazsa bellekteki durum `Free` kalır (yetkili olan
//!   odur), kayıt "kirli" işaretlenir ve sonraki her işlemde yeniden denenir.
//!
//! # Tekrar oynatma koruması (P1.E.5A, ADR-0016 §16)
//!
//! Aynı satır, etkin kısıtlamadan **bağımsız** bir yüksek su işareti taşır:
//! işlenen en büyük `request_id` ([`LedgerRecord::last_request_id`]). Kayıt
//! sürümü [`LEDGER_RECORD_VERSION`]'dır; SQL şeması (v2, tek tablo) değişmez.
//!
//! - `request_id <= last_request_id` olan istek uygulanmaz ([`SubmitOutcome::Replayed`]).
//! - İşaret ve durum **tek satırda, tek transaction'da** yazılır: ikisi
//!   birbirinden ayrı düşemez.
//! - Kısıtlama bittiğinde satır **silinmez**; durum `Free` olarak yazılır ve
//!   işaret korunur.
//! - İşaret bellekte, yazma denemesinden **önce** yükseltilir: yazma hatasında
//!   aynı istek bu süreçte yeniden uygulanamaz.
//! - Kayıt okunamıyorsa işaret bilinmez; hiçbir istek kabul edilmez
//!   ([`SubmitOutcome::LedgerUnavailable`]) ve kayıt üzerine yazılmaz.

pub mod integrity;

use restriction::persist::MAX_STATE_BYTES;
use restriction::{
    ApplyRequest, ExternalRelease, PersistedState, RestrictionMachine, RestrictionPolicy,
    RestrictionReason, RestrictionTransition, TimeSample, STATE_VERSION,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Agent deposunun (P1.C/P1.D) şema sürümü.
pub const SCHEMA_V1: u32 = 1;
/// Kısıtlama tablosunu içeren şema sürümü.
pub const SCHEMA_V2: u32 = 2;
pub const RESTRICTION_TABLE: &str = "restriction_state";
/// `restriction_state.state_version`: yüksek su işareti + çekirdek kaydı zarfı.
/// Çekirdek kayıt sürümü ([`STATE_VERSION`]) zarfın içinde ayrıca durur.
pub const LEDGER_RECORD_VERSION: u32 = 2;
/// v1'de bulunması gereken tablolar; biri eksikse geçiş yapılmaz.
pub const V1_TABLES: [&str; 5] = [
    "break_state",
    "daily_usage",
    "lifecycle_events",
    "policy_state",
    "usage_segments",
];

/// v1 → v2: yalnız yeni tablo. Tek satır (`id = 1`); kayıt sürümlü JSON'dur.
pub const MIGRATION_V2_SQL: &str = "
    CREATE TABLE restriction_state (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        state_version INTEGER NOT NULL,
        state_json TEXT NOT NULL CHECK (length(state_json) BETWEEN 1 AND 4096),
        updated_wall_ms INTEGER NOT NULL
    );
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// `user_version = 0`: agent deposu bu dosyada v1 şemasını oluşturmamış.
    NotInitialized,
    /// Şema v1: kısıtlama tablosu yok; önce [`RestrictionStore::migrate`].
    NotMigrated,
    /// Bu kodun tanımadığı daha yeni şema: dosyaya **yazılmaz**.
    NewerSchema(u32),
    /// Sürüm ile tablolar uyuşmuyor (ör. v1 tablosu eksik).
    UnexpectedSchema(String),
    /// Kayıt metni sınırı aşıyor.
    RecordTooLarge,
    /// Geçiş öncesi yedek alınamadı veya doğrulanamadı; geçiş yapılmaz.
    Backup(String),
    /// Yalnız testler: geçiş sırasında bilerek üretilen hata.
    InjectedFault(MigrationStep),
    Sqlite(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::NotInitialized => write!(f, "schema v1 not initialized"),
            StoreError::NotMigrated => write!(f, "schema v1: restriction table not migrated"),
            StoreError::NewerSchema(v) => write!(f, "newer schema v{v}: refusing to write"),
            StoreError::UnexpectedSchema(e) => write!(f, "unexpected schema: {e}"),
            StoreError::RecordTooLarge => write!(f, "restriction record too large"),
            StoreError::Backup(e) => write!(f, "backup: {e}"),
            StoreError::InjectedFault(s) => write!(f, "injected fault at {s:?}"),
            StoreError::Sqlite(e) => write!(f, "sqlite: {e}"),
        }
    }
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Sqlite(e.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationOutcome {
    /// v1 → v2 uygulandı.
    Migrated,
    /// Zaten v2; hiçbir şey değişmedi.
    AlreadyCurrent,
}

/// Geçişin adımları (yalnız hata benzetimi için).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationStep {
    AfterCreateTable,
    /// `user_version = 2` yazıldı, henüz commit edilmedi.
    AfterSetVersion,
}

/// Depodaki ham kayıt. İçerik burada **yorumlanmaz**; doğrulama çekirdektedir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRecord {
    pub state_version: u32,
    pub state_json: String,
    pub updated_wall_ms: u64,
}

/// Satırın P1.E.5A biçimi: işlenen en büyük istek kimliği + çekirdek kaydı.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerRecord {
    /// İşlenen en büyük `request_id` (0: hiç istek işlenmedi).
    pub last_request_id: u64,
    /// Çekirdeğin katı JSON kaydı; burada yorumlanmaz.
    pub state_json: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerRead {
    /// Satır yok: hiç istek işlenmedi.
    Missing,
    Record(LedgerRecord),
    /// Satır var ama çözümlenemiyor: işaret bilinmiyor. `core_text`, olayda
    /// doğru nedenin (bozuk kayıt / bilinmeyen sürüm) görünmesi için çekirdeğe
    /// verilecek metindir; kısıtlama üretemez.
    Unreadable {
        core_text: String,
    },
}

/// Depodaki zarf. Çekirdek kaydı metin olarak gömülür; böylece çekirdeğin katı
/// çözümlemesi (bilinmeyen alan, sürüm) aynen korunur.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u32,
    last_request_id: u64,
    state: String,
}

fn decode_ledger(record: &StoredRecord) -> LedgerRead {
    let invalid = || LedgerRead::Unreadable {
        core_text: "{".into(),
    };
    match record.state_version {
        LEDGER_RECORD_VERSION => match serde_json::from_str::<Envelope>(&record.state_json) {
            Ok(e) if e.version == LEDGER_RECORD_VERSION => LedgerRead::Record(LedgerRecord {
                last_request_id: e.last_request_id,
                state_json: e.state,
            }),
            _ => invalid(),
        },
        // P1.E.3 biçimi (yalnız çekirdek kaydı): işaret, kayıttaki kısıtlamanın
        // kimliğidir. Sahada böyle bir kayıt yoktur; testler ve eski CI
        // örnekleri için okunur.
        STATE_VERSION => match restriction::persist::parse(&record.state_json) {
            Ok(state) => LedgerRead::Record(LedgerRecord {
                last_request_id: state.restriction.as_ref().map_or(0, |r| r.request_id),
                state_json: record.state_json.clone(),
            }),
            // Çekirdek aynı metni yeniden sınıflandırır (bozuk / bilinmeyen sürüm).
            Err(_) => LedgerRead::Unreadable {
                core_text: record.state_json.clone(),
            },
        },
        // Satır sürümü tanınmıyor: içerik yorumlanmaz.
        other => LedgerRead::Unreadable {
            core_text: format!("{{\"version\":{other},\"restriction\":null}}"),
        },
    }
}

/// Geçiş öncesi yedeğin özeti.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupInfo {
    pub path: std::path::PathBuf,
    /// Yedeğin (ve kaynağın) içerik karması.
    pub content_hash: String,
}

pub struct RestrictionStore {
    conn: Connection,
}

fn user_version(conn: &Connection) -> rusqlite::Result<u32> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
}

fn table_exists(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n == 1)
}

impl RestrictionStore {
    /// Mevcut veritabanı dosyasını açar. Dosya oluşturmaz, şemayı değiştirmez.
    /// Günlük ayarları agent deposuyla aynıdır (WAL, `synchronous=NORMAL`).
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let conn = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        let _: String = conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        conn.execute_batch("PRAGMA synchronous=NORMAL;")?;
        Ok(RestrictionStore { conn })
    }

    /// Hazır bir bağlantıyı kullanır (agent entegrasyonu ve testler). Bağlantı
    /// ayarlarına dokunmaz.
    pub fn from_connection(conn: Connection) -> Self {
        RestrictionStore { conn }
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// WAL'ı ana dosyaya yazıp bağlantıyı kapatır.
    pub fn close(self) -> Result<(), StoreError> {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        self.conn.close().map_err(|(_, e)| e.into())
    }

    pub fn schema_version(&self) -> Result<u32, StoreError> {
        Ok(user_version(&self.conn)?)
    }

    /// v1 → v2. İdempotent: v2'de hiçbir şey yapmaz. v0 ve bilinmeyen yeni
    /// sürümlerde dosyaya yazmaz.
    pub fn migrate(&mut self) -> Result<MigrationOutcome, StoreError> {
        self.migrate_with_fault(None)
    }

    /// [`Self::migrate`]; `fault` verilirse o adımda hata üretir (geri alma testi).
    #[doc(hidden)]
    pub fn migrate_with_fault(
        &mut self,
        fault: Option<MigrationStep>,
    ) -> Result<MigrationOutcome, StoreError> {
        // IMMEDIATE: sürüm denetimi ile yazma arasında başka yazar araya giremez.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        match user_version(&tx)? {
            0 => return Err(StoreError::NotInitialized),
            SCHEMA_V1 => {}
            SCHEMA_V2 => {
                return if table_exists(&tx, RESTRICTION_TABLE)? {
                    Ok(MigrationOutcome::AlreadyCurrent)
                } else {
                    Err(StoreError::UnexpectedSchema(
                        "v2 without restriction_state".into(),
                    ))
                };
            }
            newer => return Err(StoreError::NewerSchema(newer)),
        }
        for table in V1_TABLES {
            if !table_exists(&tx, table)? {
                return Err(StoreError::UnexpectedSchema(format!(
                    "v1 table missing: {table}"
                )));
            }
        }
        let inject = |step| match fault {
            Some(f) if f == step => Err(StoreError::InjectedFault(step)),
            _ => Ok(()),
        };
        tx.execute_batch(MIGRATION_V2_SQL)?;
        inject(MigrationStep::AfterCreateTable)?;
        tx.execute_batch(&format!("PRAGMA user_version = {SCHEMA_V2};"))?;
        inject(MigrationStep::AfterSetVersion)?;
        tx.commit()?;
        // Hata durumunda `tx` düşer ve her şey geri alınır.
        Ok(MigrationOutcome::Migrated)
    }

    fn require_v2(conn: &Connection) -> Result<(), StoreError> {
        match user_version(conn)? {
            SCHEMA_V2 => Ok(()),
            0 => Err(StoreError::NotInitialized),
            SCHEMA_V1 => Err(StoreError::NotMigrated),
            newer => Err(StoreError::NewerSchema(newer)),
        }
    }

    /// Ham kaydı okur. `None`: kayıt yok.
    pub fn load(&self) -> Result<Option<StoredRecord>, StoreError> {
        Self::require_v2(&self.conn)?;
        Ok(self
            .conn
            .query_row(
                "SELECT state_version, state_json, updated_wall_ms FROM restriction_state WHERE id = 1",
                [],
                |r| {
                    Ok(StoredRecord {
                        state_version: r.get(0)?,
                        state_json: r.get(1)?,
                        updated_wall_ms: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
                    })
                },
            )
            .optional()?)
    }

    /// Kaydı atomik olarak yazar (tek satır; ya eski ya yeni kayıt görünür).
    pub fn save(&mut self, state: &PersistedState, wall_ms: u64) -> Result<(), StoreError> {
        let json = state.to_json();
        if json.is_empty() || json.len() > MAX_STATE_BYTES {
            return Err(StoreError::RecordTooLarge);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::require_v2(&tx)?;
        tx.execute(
            "INSERT INTO restriction_state (id, state_version, state_json, updated_wall_ms)
             VALUES (1, ?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET
                state_version = excluded.state_version,
                state_json = excluded.state_json,
                updated_wall_ms = excluded.updated_wall_ms",
            params![
                state.version,
                json,
                i64::try_from(wall_ms).unwrap_or(i64::MAX)
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Satırı P1.E.5A biçiminde okur.
    pub fn load_ledger(&self) -> Result<LedgerRead, StoreError> {
        Ok(match self.load()? {
            None => LedgerRead::Missing,
            Some(record) => decode_ledger(&record),
        })
    }

    /// İşareti ve durumu **tek satırda** atomik olarak yazar.
    pub fn save_ledger(
        &mut self,
        last_request_id: u64,
        state: &PersistedState,
        wall_ms: u64,
    ) -> Result<(), StoreError> {
        let json = serde_json::to_string(&Envelope {
            version: LEDGER_RECORD_VERSION,
            last_request_id,
            state: state.to_json(),
        })
        .map_err(|e| StoreError::Sqlite(e.to_string()))?;
        if json.is_empty() || json.len() > MAX_STATE_BYTES {
            return Err(StoreError::RecordTooLarge);
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::require_v2(&tx)?;
        tx.execute(
            "INSERT INTO restriction_state (id, state_version, state_json, updated_wall_ms)
             VALUES (1, ?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET
                state_version = excluded.state_version,
                state_json = excluded.state_json,
                updated_wall_ms = excluded.updated_wall_ms",
            params![
                LEDGER_RECORD_VERSION,
                json,
                i64::try_from(wall_ms).unwrap_or(i64::MAX)
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// v1 veritabanının tutarlı yedeğini `target` dosyasına alır ve doğrular.
    ///
    /// `VACUUM INTO` kullanılır: çalışan bağlantının okuma anlık görüntüsünden
    /// (WAL içeriği dahil) yeni ve bağımsız bir veritabanı dosyası üretir. Düz
    /// dosya kopyası kullanılmaz. Yedek; bütünlük denetimi, şema sürümü ve
    /// kaynakla **içerik karması eşitliği** ile doğrulanır. Doğrulanamayan
    /// yedek silinir ve hata döner.
    pub fn backup_v1(&self, target: &Path) -> Result<BackupInfo, StoreError> {
        match user_version(&self.conn)? {
            SCHEMA_V1 => {}
            other => {
                return Err(StoreError::Backup(format!(
                    "source schema v{other}, expected v{SCHEMA_V1}"
                )))
            }
        }
        if target.exists() {
            return Err(StoreError::Backup("target already exists".into()));
        }
        let text = target
            .to_str()
            .ok_or_else(|| StoreError::Backup("target path is not UTF-8".into()))?;
        let verify = || -> Result<String, StoreError> {
            let source_hash = integrity::content_hash(&self.conn, &[])?;
            self.conn
                .execute("VACUUM INTO ?1", [text])
                .map_err(|e| StoreError::Backup(format!("vacuum into: {e}")))?;
            let copy =
                Connection::open_with_flags(target, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .map_err(|e| StoreError::Backup(format!("open copy: {e}")))?;
            if !integrity::integrity_ok(&copy)? {
                return Err(StoreError::Backup("copy failed integrity_check".into()));
            }
            if user_version(&copy)? != SCHEMA_V1 {
                return Err(StoreError::Backup("copy has a different schema".into()));
            }
            let copy_hash = integrity::content_hash(&copy, &[])?;
            if copy_hash != source_hash {
                return Err(StoreError::Backup("copy content differs".into()));
            }
            Ok(copy_hash)
        };
        match verify() {
            Ok(content_hash) => Ok(BackupInfo {
                path: target.to_path_buf(),
                content_hash,
            }),
            Err(e) => {
                let _ = std::fs::remove_file(target);
                Err(match e {
                    StoreError::Backup(_) => e,
                    other => StoreError::Backup(other.to_string()),
                })
            }
        }
    }

    /// Kısıtlama kaydını siler. Tekrarlanabilir; kullanım süresi tablolarına
    /// dokunmaz. Dönüş: bir kayıt silindi mi.
    pub fn clear(&mut self) -> Result<bool, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        Self::require_v2(&tx)?;
        let removed = tx.execute("DELETE FROM restriction_state", [])?;
        tx.commit()?;
        Ok(removed > 0)
    }
}

/// Durum makinesi + depo. Her kalıcı değişiklik hemen yazılır; yazılamazsa
/// güvenli yönde (serbest) davranılır.
pub struct PersistedMachine {
    machine: RestrictionMachine,
    store: RestrictionStore,
    /// Depoda yazılamamış (veya okunamamış) eski bir kayıt kalmış olabilir.
    storage_dirty: bool,
    last_error: Option<StoreError>,
    /// İşlenen en büyük istek kimliği (tekrar oynatma koruması).
    last_request_id: u64,
    /// Kayıt okunabildi; `false` ise işaret bilinmez ve istek kabul edilmez.
    ledger_readable: bool,
}

/// Denetim dosyasından gelen, güven denetiminden geçmiş istek.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlSubmission {
    pub request_id: u64,
    pub action: ControlAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlAction {
    Apply { duration_secs: u32 },
    Release,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmitOutcome {
    /// Bu kimlik (veya daha büyüğü) daha önce işlendi: hiçbir şey yapılmadı.
    Replayed { last_request_id: u64 },
    /// İşaret okunamadı: istek kabul edilmez.
    LedgerUnavailable,
    /// İstek **bir kez** işlendi (kabul veya ret); kimlik tüketildi.
    Processed(RestrictionTransition),
}

impl PersistedMachine {
    /// Süreç başlangıcı: kaydı yükler ve çekirdeğin kurallarıyla yeniden
    /// doğrular. Sonuç `Free` ise kayıt silinir.
    pub fn restore(
        store: RestrictionStore,
        policy: RestrictionPolicy,
        now: &TimeSample,
    ) -> (Self, RestrictionTransition) {
        let (text, last_request_id, ledger_readable, load_error) = match store.load_ledger() {
            Ok(LedgerRead::Missing) => (None, 0, true, None),
            Ok(LedgerRead::Record(r)) => (Some(r.state_json), r.last_request_id, true, None),
            // İşaret bilinmiyor: kayıt yorumlanmaz, üzerine yazılmaz.
            Ok(LedgerRead::Unreadable { core_text }) => (Some(core_text), 0, false, None),
            Err(e) => (None, 0, false, Some(e)),
        };
        let (machine, transition) = RestrictionMachine::restore(policy, text.as_deref(), now);
        let mut pm = PersistedMachine {
            machine,
            store,
            storage_dirty: load_error.is_some(),
            last_error: load_error,
            last_request_id,
            ledger_readable,
        };
        let forced = pm.sync(transition.persist, now);
        (pm, Self::merged(transition, forced))
    }

    pub fn machine(&self) -> &RestrictionMachine {
        &self.machine
    }

    pub fn store(&self) -> &RestrictionStore {
        &self.store
    }

    pub fn into_store(self) -> RestrictionStore {
        self.store
    }

    /// İşlenen en büyük istek kimliği.
    pub fn last_request_id(&self) -> u64 {
        self.last_request_id
    }

    /// Kayıt okunabildi mi (okunamadıysa hiçbir istek kabul edilmez).
    pub fn ledger_readable(&self) -> bool {
        self.ledger_readable
    }

    /// Depoda temizlenmeyi bekleyen bir kayıt olabilir.
    pub fn storage_dirty(&self) -> bool {
        self.storage_dirty
    }

    pub fn last_error(&self) -> Option<&StoreError> {
        self.last_error.as_ref()
    }

    /// Bellekteki durumu depoya yansıtır. Kısıtlıyken yazılamazsa kısıtlamayı
    /// kaldırır ve o geçişi döndürür.
    fn sync(&mut self, persist: bool, now: &TimeSample) -> Option<RestrictionTransition> {
        if !self.ledger_readable {
            // Okunamayan kaydın üzerine yazılmaz; kalıcı olmayan kısıtlama da
            // sürdürülmez.
            return self
                .machine
                .is_restricted()
                .then(|| self.machine.release(ExternalRelease::StorageRecovered));
        }
        if !(persist || self.storage_dirty) {
            return None;
        }
        let wall = now.wall_ms.unwrap_or(0);
        let saved = self
            .store
            .save_ledger(self.last_request_id, &self.machine.persisted(), wall);
        match saved {
            Ok(()) => {
                self.storage_dirty = false;
                None
            }
            Err(e) => {
                self.last_error = Some(e);
                self.storage_dirty = true;
                if !self.machine.is_restricted() {
                    // Bellekteki `Free` yetkilidir; kayıt sonra yeniden denenir.
                    return None;
                }
                // Kalıcı olmayan kısıtlama sürdürülmez. Satır silinmez: işaret
                // korunmalıdır; serbest durum bir kez daha yazılmaya çalışılır.
                let forced = self.machine.release(ExternalRelease::StorageRecovered);
                if self
                    .store
                    .save_ledger(self.last_request_id, &self.machine.persisted(), wall)
                    .is_ok()
                {
                    self.storage_dirty = false;
                }
                Some(forced)
            }
        }
    }

    fn merged(
        mut first: RestrictionTransition,
        forced: Option<RestrictionTransition>,
    ) -> RestrictionTransition {
        let Some(forced) = forced else {
            return first;
        };
        first.events.extend(forced.events);
        RestrictionTransition {
            outcome: forced.outcome,
            events: first.events,
            // Uygulama + zorunlu serbest bırakma: net durum değişmedi.
            state_changed: false,
            persist: true,
        }
    }

    /// Güven denetiminden geçmiş denetim isteğini **en çok bir kez** işler.
    ///
    /// Kimlik, sonuç ne olursa olsun (kabul, ret, yazma hatası) tüketilir:
    /// aynı dosya yerinde kalsa da, silinip yeniden oluşturulsa da bir daha
    /// uygulanmaz.
    pub fn submit(&mut self, submission: &ControlSubmission, now: &TimeSample) -> SubmitOutcome {
        if !self.ledger_readable {
            return SubmitOutcome::LedgerUnavailable;
        }
        if submission.request_id <= self.last_request_id {
            return SubmitOutcome::Replayed {
                last_request_id: self.last_request_id,
            };
        }
        // Önce bellekte: yazma başarısız olsa da bu süreç isteği yinelemez.
        self.last_request_id = submission.request_id;
        let t = match submission.action {
            ControlAction::Apply { duration_secs } => self.machine.apply(
                &ApplyRequest {
                    reason: RestrictionReason::DevFile,
                    request_id: submission.request_id,
                    duration_secs: Some(i64::from(duration_secs)),
                },
                now,
            ),
            ControlAction::Release => self.machine.release(ExternalRelease::Admin),
        };
        // İşaret değişti: durum değişmese de satır yazılır.
        let forced = self.sync(true, now);
        SubmitOutcome::Processed(Self::merged(t, forced))
    }

    /// Alt düzey uygulama; **tekrar oynatma denetimi yapmaz** (kimliği yalnız
    /// işarete işler). Agent [`Self::submit`] kullanır.
    pub fn apply(&mut self, req: &ApplyRequest, now: &TimeSample) -> RestrictionTransition {
        self.last_request_id = self.last_request_id.max(req.request_id);
        let t = self.machine.apply(req, now);
        let forced = self.sync(t.persist, now);
        Self::merged(t, forced)
    }

    pub fn tick(&mut self, now: &TimeSample) -> RestrictionTransition {
        let t = self.machine.tick(now);
        let forced = self.sync(t.persist, now);
        Self::merged(t, forced)
    }

    pub fn release(&mut self, why: ExternalRelease, now: &TimeSample) -> RestrictionTransition {
        let t = self.machine.release(why);
        self.sync(t.persist, now);
        t
    }

    /// Süren kısıtlamanın tüketimini depoya yazar (düzenli kayıt aralığı için).
    /// Yazılamazsa kısıtlama kaldırılır.
    pub fn checkpoint(&mut self, now: &TimeSample) -> Option<RestrictionTransition> {
        self.sync(true, now)
    }
}
