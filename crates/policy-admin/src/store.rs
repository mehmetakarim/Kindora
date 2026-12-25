//! Yönetilen politika deposu: **ayrı** SQLite dosyası (`kindora-policy.db`).
//!
//! - Kullanım veritabanından (`kindora.db`) bağımsızdır: onun şemasına
//!   dokunulmaz, geçiş gerekmez, eski ikililer bu dosyayı görmez.
//! - Güncel politika tek satırdır; her istek (uygulanan veya reddedilen)
//!   `policy_changes` tablosuna eklenir. Güncelleme ve kayıt **tek işlemde**
//!   yazılır: ya ikisi de olur ya hiçbiri.
//! - Dosya açılamazsa ya da bozuksa depo kullanılamaz sayılır; çağıran yazma
//!   kapısını kapatır ve önceki kaynaklara (DEV dosyası / varsayılan) döner.
//!   Bozuk dosya **silinmez** (denetim kaydı içerir).

use ipc_protocol::{
    ManagedPolicyMeta, PolicyChange, PolicyChangeOutcome, PolicyRules,
    POLICY_DOCUMENT_SCHEMA_VERSION,
};
use rusqlite::{params, Connection, OptionalExtension};
use screen_time::policy::Policy;
use std::path::Path;

pub const POLICY_DB_FILE_NAME: &str = "kindora-policy.db";
pub const POLICY_STORE_SCHEMA_VERSION: u32 = 1;
/// Saklanan en fazla geçmiş kaydı.
pub const MAX_CHANGE_ROWS: i64 = 500;

const SCHEMA_V1: &str = "
    CREATE TABLE managed_policy (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        policy_id TEXT NOT NULL,
        revision INTEGER NOT NULL CHECK (revision >= 1),
        device_id TEXT,
        child_id TEXT,
        rules_json TEXT NOT NULL,
        updated_wall_ms INTEGER NOT NULL,
        updated_by TEXT NOT NULL
    );
    CREATE TABLE policy_meta (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        last_request_id INTEGER NOT NULL
    );
    INSERT INTO policy_meta (id, last_request_id) VALUES (1, 0);
    CREATE TABLE policy_changes (
        id INTEGER PRIMARY KEY,
        wall_ms INTEGER NOT NULL,
        request_id INTEGER NOT NULL,
        outcome TEXT NOT NULL,
        code TEXT,
        from_revision INTEGER NOT NULL,
        to_revision INTEGER NOT NULL,
        authority TEXT NOT NULL,
        rules_json TEXT
    );
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    Open(String),
    Corrupt(String),
    NewerSchema(u32),
    Write(String),
}

impl StoreError {
    pub fn code(&self) -> &'static str {
        match self {
            StoreError::Open(_) => "policy_store_open_failed",
            StoreError::Corrupt(_) => "policy_store_corrupt",
            StoreError::NewerSchema(_) => "policy_store_newer_schema",
            StoreError::Write(_) => "policy_store_write_failed",
        }
    }
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Open(e) | StoreError::Corrupt(e) | StoreError::Write(e) => {
                write!(f, "{}: {e}", self.code())
            }
            StoreError::NewerSchema(v) => write!(f, "{}: found={v}", self.code()),
        }
    }
}

/// Depodan okunan, doğrulanmış yönetilen politika.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Managed {
    pub meta: ManagedPolicyMeta,
    pub rules: PolicyRules,
    pub policy: Policy,
}

#[derive(Debug)]
pub struct PolicyStore {
    conn: Connection,
}

fn to_i64(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

fn write_err(e: rusqlite::Error) -> StoreError {
    StoreError::Write(e.to_string())
}

impl PolicyStore {
    fn init(mut conn: Connection) -> Result<PolicyStore, StoreError> {
        let corrupt = |e: rusqlite::Error| StoreError::Corrupt(e.to_string());
        let check: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(corrupt)?;
        if check != "ok" {
            return Err(StoreError::Corrupt(format!("quick_check: {check}")));
        }
        conn.busy_timeout(std::time::Duration::from_secs(2))
            .map_err(corrupt)?;
        let _: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
            .map_err(corrupt)?;
        // Politika değişikliği seyrek ve önemlidir: tam eşitleme.
        conn.execute_batch("PRAGMA synchronous=FULL;")
            .map_err(corrupt)?;
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(corrupt)?;
        if version > POLICY_STORE_SCHEMA_VERSION {
            return Err(StoreError::NewerSchema(version));
        }
        if version == 0 {
            let tx = conn.transaction().map_err(write_err)?;
            tx.execute_batch(SCHEMA_V1).map_err(write_err)?;
            tx.execute_batch(&format!(
                "PRAGMA user_version = {POLICY_STORE_SCHEMA_VERSION};"
            ))
            .map_err(write_err)?;
            tx.commit().map_err(write_err)?;
        }
        Ok(PolicyStore { conn })
    }

    /// `dir` içindeki depoyu açar (yoksa oluşturur). Klasör izinlerini çağıran
    /// hazırlar (agent veri klasörü: yalnız LocalService / yöneticiler).
    pub fn open(dir: &Path) -> Result<PolicyStore, StoreError> {
        std::fs::create_dir_all(dir).map_err(|e| StoreError::Open(e.to_string()))?;
        let conn = Connection::open(dir.join(POLICY_DB_FILE_NAME))
            .map_err(|e| StoreError::Open(e.to_string()))?;
        Self::init(conn)
    }

    /// Bellek içi depo (testler).
    pub fn in_memory() -> PolicyStore {
        Self::init(Connection::open_in_memory().expect("in-memory sqlite")).expect("schema")
    }

    pub fn last_request_id(&self) -> u64 {
        self.conn
            .query_row(
                "SELECT last_request_id FROM policy_meta WHERE id = 1",
                [],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| u64::try_from(v).unwrap_or(0))
            .unwrap_or(0)
    }

    /// Güncel yönetilen politika. `Ok(None)`: henüz kaydedilmedi.
    /// `Err`: kayıt var ama okunamıyor ya da geçersiz (elle bozulmuş).
    pub fn current(&self) -> Result<Option<Managed>, StoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT policy_id, revision, device_id, child_id, rules_json, updated_wall_ms, updated_by
                 FROM managed_policy WHERE id = 1",
                [],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, String>(6)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| StoreError::Corrupt(e.to_string()))?;
        let Some((policy_id, revision, device_id, child_id, rules_json, at, by)) = row else {
            return Ok(None);
        };
        let invalid = |what: &str| StoreError::Corrupt(format!("managed_policy: {what}"));
        let revision = u32::try_from(revision).map_err(|_| invalid("revision"))?;
        let rules: PolicyRules =
            serde_json::from_str(&rules_json).map_err(|_| invalid("rules_json"))?;
        let policy = Policy::from_rules(revision, &rules).map_err(|_| invalid("rules"))?;
        Ok(Some(Managed {
            meta: ManagedPolicyMeta {
                schema_version: POLICY_DOCUMENT_SCHEMA_VERSION,
                policy_id,
                revision,
                device_id,
                child_id,
                updated_at_ms: u64::try_from(at).unwrap_or(0),
                updated_by: by,
            },
            rules,
            policy,
        }))
    }

    fn insert_change(
        tx: &rusqlite::Transaction<'_>,
        change: &PolicyChange,
        rules: Option<&PolicyRules>,
    ) -> rusqlite::Result<()> {
        tx.execute(
            "INSERT INTO policy_changes (wall_ms, request_id, outcome, code, from_revision, to_revision, authority, rules_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                to_i64(change.at_ms),
                to_i64(change.request_id),
                change.outcome.as_str(),
                change.code,
                change.from_revision,
                change.to_revision,
                change.authority,
                rules.map(|r| serde_json::to_string(r).expect("rules serialize")),
            ],
        )?;
        tx.execute(
            "DELETE FROM policy_changes WHERE id <= (SELECT max(id) FROM policy_changes) - ?1",
            [MAX_CHANGE_ROWS],
        )?;
        if change.request_id > 0 {
            tx.execute(
                "UPDATE policy_meta SET last_request_id = max(last_request_id, ?1) WHERE id = 1",
                [to_i64(change.request_id)],
            )?;
        }
        Ok(())
    }

    /// Yeni politikayı ve değişiklik kaydını **tek işlemde** yazar.
    pub fn apply(
        &mut self,
        meta: &ManagedPolicyMeta,
        rules: &PolicyRules,
        change: &PolicyChange,
    ) -> Result<(), StoreError> {
        let tx = self.conn.transaction().map_err(write_err)?;
        tx.execute(
            "INSERT INTO managed_policy (id, policy_id, revision, device_id, child_id, rules_json, updated_wall_ms, updated_by)
             VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET policy_id = excluded.policy_id, revision = excluded.revision,
                 device_id = excluded.device_id, child_id = excluded.child_id, rules_json = excluded.rules_json,
                 updated_wall_ms = excluded.updated_wall_ms, updated_by = excluded.updated_by",
            params![
                meta.policy_id,
                meta.revision,
                meta.device_id,
                meta.child_id,
                serde_json::to_string(rules).expect("rules serialize"),
                to_i64(meta.updated_at_ms),
                meta.updated_by,
            ],
        )
        .map_err(write_err)?;
        Self::insert_change(&tx, change, Some(rules)).map_err(write_err)?;
        tx.commit().map_err(write_err)
    }

    /// Reddedilen bir isteği kaydeder (politika değişmez).
    pub fn record(&mut self, change: &PolicyChange) -> Result<(), StoreError> {
        let tx = self.conn.transaction().map_err(write_err)?;
        Self::insert_change(&tx, change, None).map_err(write_err)?;
        tx.commit().map_err(write_err)
    }

    /// En yeni önce, en çok `limit` kayıt.
    pub fn history(&self, limit: usize) -> Vec<PolicyChange> {
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT wall_ms, request_id, outcome, code, from_revision, to_revision, authority
             FROM policy_changes ORDER BY id DESC LIMIT ?1",
        ) else {
            return vec![];
        };
        let rows = stmt.query_map([limit as i64], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, String>(6)?,
            ))
        });
        let Ok(rows) = rows else { return vec![] };
        rows.filter_map(Result::ok)
            .filter_map(|(at, id, outcome, code, from, to, authority)| {
                Some(PolicyChange {
                    at_ms: u64::try_from(at).ok()?,
                    request_id: u64::try_from(id).ok()?,
                    outcome: PolicyChangeOutcome::parse(&outcome)?,
                    code,
                    from_revision: u32::try_from(from).ok()?,
                    to_revision: u32::try_from(to).ok()?,
                    authority,
                })
            })
            .collect()
    }

    pub fn change_count(&self) -> u64 {
        self.conn
            .query_row("SELECT count(*) FROM policy_changes", [], |r| {
                r.get::<_, i64>(0)
            })
            .map(|v| u64::try_from(v).unwrap_or(0))
            .unwrap_or(0)
    }

    /// Yalnız testler: bir sonraki yazmaların başarısız olmasını sağlar.
    #[doc(hidden)]
    pub fn break_writes_for_tests(&self) {
        let _ = self.conn.execute_batch("PRAGMA query_only = ON;");
    }

    #[doc(hidden)]
    pub fn repair_writes_for_tests(&self) {
        let _ = self.conn.execute_batch("PRAGMA query_only = OFF;");
    }
}
