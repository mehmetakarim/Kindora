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

pub mod integrity;

use restriction::persist::MAX_STATE_BYTES;
use restriction::{
    ApplyRequest, ExternalRelease, PersistedState, RestrictionMachine, RestrictionPolicy,
    RestrictionTransition, TimeSample, STATE_VERSION,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::path::Path;

/// Agent deposunun (P1.C/P1.D) şema sürümü.
pub const SCHEMA_V1: u32 = 1;
/// Kısıtlama tablosunu içeren şema sürümü.
pub const SCHEMA_V2: u32 = 2;
pub const RESTRICTION_TABLE: &str = "restriction_state";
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
    /// Depoda silinememiş (veya okunamamış) eski bir kayıt kalmış olabilir.
    storage_dirty: bool,
    last_error: Option<StoreError>,
}

impl PersistedMachine {
    /// Süreç başlangıcı: kaydı yükler ve çekirdeğin kurallarıyla yeniden
    /// doğrular. Sonuç `Free` ise kayıt silinir.
    pub fn restore(
        store: RestrictionStore,
        policy: RestrictionPolicy,
        now: &TimeSample,
    ) -> (Self, RestrictionTransition) {
        let (text, load_error) = match store.load() {
            Ok(Some(r)) if r.state_version == STATE_VERSION => (Some(r.state_json), None),
            // Satır sürümü tanınmıyor: içeriği yorumlamadan çekirdeğe "bilinmeyen
            // sürüm" olarak bildirilir.
            Ok(Some(r)) => (
                Some(format!(
                    "{{\"version\":{},\"restriction\":null}}",
                    r.state_version
                )),
                None,
            ),
            Ok(None) => (None, None),
            Err(e) => (None, Some(e)),
        };
        let (machine, transition) = RestrictionMachine::restore(policy, text.as_deref(), now);
        let mut pm = PersistedMachine {
            machine,
            store,
            storage_dirty: load_error.is_some(),
            last_error: load_error,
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
        if self.machine.is_restricted() {
            if !persist {
                return None;
            }
            let wall = now.wall_ms.unwrap_or(0);
            match self.store.save(&self.machine.persisted(), wall) {
                Ok(()) => {
                    self.storage_dirty = false;
                    None
                }
                Err(e) => {
                    // Kalıcı olmayan kısıtlama sürdürülmez.
                    self.last_error = Some(e);
                    let forced = self.machine.release(ExternalRelease::StorageRecovered);
                    self.storage_dirty = self.store.clear().is_err();
                    Some(forced)
                }
            }
        } else {
            if persist || self.storage_dirty {
                match self.store.clear() {
                    Ok(_) => self.storage_dirty = false,
                    Err(e) => {
                        // Bellekteki `Free` yetkilidir; kayıt sonra yeniden denenir.
                        self.storage_dirty = true;
                        self.last_error = Some(e);
                    }
                }
            }
            None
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

    pub fn apply(&mut self, req: &ApplyRequest, now: &TimeSample) -> RestrictionTransition {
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
