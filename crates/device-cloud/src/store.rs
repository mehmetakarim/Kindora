//! Bulut durumu deposu: **ayrı** SQLite dosyası (`kindora-cloud.db`).
//!
//! `kindora.db` ve `kindora-policy.db` dosyalarına dokunmaz; geçiş gerekmez.
//! Eşleştirmenin kaldırılması ya da bu dosyanın bozulması yerel kuralları ve
//! kullanım verisini etkilemez. Bozuk dosya **silinmez**; bulut özelliği kapanır.
//!
//! Saklananlar sır değildir: kimlikler, görünen adlar ve anahtarın **adı**.

use crate::protocol::Identity;
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::Path;

pub const CLOUD_DB_FILE_NAME: &str = "kindora-cloud.db";
pub const CLOUD_STORE_SCHEMA_VERSION: u32 = 2;

const SCHEMA_V1: &str = "
    CREATE TABLE cloud_state (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        phase TEXT NOT NULL CHECK (phase IN ('unpaired', 'pending', 'paired')),
        server TEXT,
        key_name TEXT,
        pairing_id TEXT,
        expires_wall_ms INTEGER,
        device_id TEXT,
        device_name TEXT,
        family_name TEXT,
        child_name TEXT,
        paired_wall_ms INTEGER,
        last_sync_wall_ms INTEGER,
        policy_version INTEGER NOT NULL DEFAULT 0,
        last_result TEXT
    );
    INSERT INTO cloud_state (id, phase) VALUES (1, 'unpaired');
    CREATE TABLE retired_keys (key_name TEXT PRIMARY KEY);
";

/// P2.C: isteyen hesabın türü ve açık kurtarma başvurusu. Var olan satır korunur.
const SCHEMA_V2: &str = "
    ALTER TABLE cloud_state ADD COLUMN account_kind TEXT;
    ALTER TABLE cloud_state ADD COLUMN recovery_id TEXT;
    ALTER TABLE cloud_state ADD COLUMN recovery_account TEXT;
";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(pub &'static str);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub server: String,
    pub key_name: String,
    pub pairing_id: String,
    pub expires_wall_ms: u64,
    /// Kodu isteyen Windows hesabının türü (`AccountKind::as_str`).
    pub account: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paired {
    pub server: String,
    pub key_name: String,
    pub identity: Identity,
    pub paired_wall_ms: u64,
    pub last_sync_wall_ms: Option<u64>,
    pub policy_version: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Unpaired,
    Pending(Pending),
    Paired(Paired),
}

#[derive(Debug)]
pub struct CloudStore {
    conn: Connection,
}

const WRITE: StoreError = StoreError("cloud_store_write_failed");
const CORRUPT: StoreError = StoreError("cloud_store_corrupt");

fn ms(v: u64) -> i64 {
    i64::try_from(v).unwrap_or(i64::MAX)
}

fn u(r: &Row<'_>, i: usize) -> rusqlite::Result<Option<u64>> {
    Ok(r.get::<_, Option<i64>>(i)?.map(|v| v.max(0) as u64))
}

impl CloudStore {
    fn init(mut conn: Connection) -> Result<Self, StoreError> {
        let check: String = conn
            .query_row("PRAGMA quick_check", [], |r| r.get(0))
            .map_err(|_| CORRUPT)?;
        if check != "ok" {
            return Err(CORRUPT);
        }
        conn.busy_timeout(std::time::Duration::from_secs(2))
            .map_err(|_| CORRUPT)?;
        let _: String = conn
            .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
            .map_err(|_| CORRUPT)?;
        conn.execute_batch("PRAGMA synchronous=FULL;")
            .map_err(|_| CORRUPT)?;
        let version: u32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| CORRUPT)?;
        if version > CLOUD_STORE_SCHEMA_VERSION {
            return Err(StoreError("cloud_store_newer_schema"));
        }
        if version < CLOUD_STORE_SCHEMA_VERSION {
            let tx = conn.transaction().map_err(|_| WRITE)?;
            if version == 0 {
                tx.execute_batch(SCHEMA_V1).map_err(|_| WRITE)?;
            }
            tx.execute_batch(SCHEMA_V2).map_err(|_| WRITE)?;
            tx.execute_batch(&format!(
                "PRAGMA user_version = {CLOUD_STORE_SCHEMA_VERSION};"
            ))
            .map_err(|_| WRITE)?;
            tx.commit().map_err(|_| WRITE)?;
        }
        Ok(CloudStore { conn })
    }

    /// Klasör izinlerini çağıran hazırlar (agent veri klasörü).
    pub fn open(dir: &Path) -> Result<Self, StoreError> {
        let conn = Connection::open(dir.join(CLOUD_DB_FILE_NAME))
            .map_err(|_| StoreError("cloud_store_open_failed"))?;
        Self::init(conn)
    }

    pub fn phase(&self) -> Result<Phase, StoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT phase, server, key_name, pairing_id, expires_wall_ms, device_id, device_name,
                        family_name, child_name, paired_wall_ms, last_sync_wall_ms, policy_version,
                        account_kind
                   FROM cloud_state WHERE id = 1",
                [],
                |r| {
                    let phase: String = r.get(0)?;
                    let s = |i| r.get::<_, Option<String>>(i);
                    Ok(match phase.as_str() {
                        "unpaired" => Some(Phase::Unpaired),
                        "pending" => (|| {
                            Some(Phase::Pending(Pending {
                                server: s(1).ok()??,
                                key_name: s(2).ok()??,
                                pairing_id: s(3).ok()??,
                                expires_wall_ms: u(r, 4).ok()??,
                                account: s(12).ok()?.unwrap_or_else(|| "unknown".into()),
                            }))
                        })(),
                        _ => (|| {
                            Some(Phase::Paired(Paired {
                                server: s(1).ok()??,
                                key_name: s(2).ok()??,
                                identity: Identity {
                                    device_id: s(5).ok()??,
                                    device_name: s(6).ok()??,
                                    family_name: s(7).ok()??,
                                    child_name: s(8).ok()??,
                                },
                                paired_wall_ms: u(r, 9).ok()??,
                                last_sync_wall_ms: u(r, 10).ok()?,
                                policy_version: r.get(11).ok()?,
                            }))
                        })(),
                    })
                },
            )
            .optional()
            .map_err(|_| CORRUPT)?;
        row.flatten().ok_or(CORRUPT)
    }

    pub fn last_result(&self) -> Option<String> {
        self.conn
            .query_row(
                "SELECT last_result FROM cloud_state WHERE id = 1",
                [],
                |r| r.get(0),
            )
            .unwrap_or(None)
    }

    /// Anahtar artık kullanımda: aynı işlemde silinecekler listesinden çıkar.
    pub fn set_pending(&mut self, p: &Pending) -> Result<(), StoreError> {
        let tx = self.conn.transaction().map_err(|_| WRITE)?;
        tx.execute(
            "DELETE FROM retired_keys WHERE key_name = ?1",
            [&p.key_name],
        )
        .map_err(|_| WRITE)?;
        tx.execute(
            "UPDATE cloud_state SET phase='pending', server=?1, key_name=?2, pairing_id=?3,
                expires_wall_ms=?4, device_id=NULL, device_name=NULL, family_name=NULL,
                child_name=NULL, paired_wall_ms=NULL, last_sync_wall_ms=NULL, policy_version=0,
                last_result=NULL, account_kind=?5, recovery_id=NULL, recovery_account=NULL
              WHERE id=1",
            params![
                p.server,
                p.key_name,
                p.pairing_id,
                ms(p.expires_wall_ms),
                p.account
            ],
        )
        .map_err(|_| WRITE)?;
        tx.commit().map_err(|_| WRITE)
    }

    pub fn set_paired(&mut self, p: &Paired) -> Result<(), StoreError> {
        let i = &p.identity;
        self.replace(
            "UPDATE cloud_state SET phase='paired', server=?1, key_name=?2, pairing_id=NULL,
                expires_wall_ms=NULL, device_id=?3, device_name=?4, family_name=?5, child_name=?6,
                paired_wall_ms=?7, last_sync_wall_ms=?8, policy_version=?9, last_result='paired'
              WHERE id=1",
            params![
                p.server,
                p.key_name,
                i.device_id,
                i.device_name,
                i.family_name,
                i.child_name,
                ms(p.paired_wall_ms),
                p.last_sync_wall_ms.map(ms),
                p.policy_version
            ],
        )
    }

    /// Eşleştirmeyi kapatır ve anahtarı **aynı işlemde** silinecekler listesine
    /// alır: silme yarıda kalırsa sonraki başlangıçta tamamlanır.
    pub fn set_unpaired(&mut self, key_name: &str, result: &str) -> Result<(), StoreError> {
        let tx = self.conn.transaction().map_err(|_| WRITE)?;
        tx.execute(
            "INSERT OR IGNORE INTO retired_keys (key_name) VALUES (?1)",
            [key_name],
        )
        .map_err(|_| WRITE)?;
        tx.execute(
            "UPDATE cloud_state SET phase='unpaired', server=NULL, key_name=NULL, pairing_id=NULL,
                expires_wall_ms=NULL, device_id=NULL, device_name=NULL, family_name=NULL,
                child_name=NULL, paired_wall_ms=NULL, last_sync_wall_ms=NULL, policy_version=0,
                last_result=?1, account_kind=NULL, recovery_id=NULL, recovery_account=NULL
              WHERE id=1",
            [result],
        )
        .map_err(|_| WRITE)?;
        tx.commit().map_err(|_| WRITE)
    }

    /// Açık kurtarma başvurusu: (kimlik, isteyen hesabın türü).
    pub fn recovery(&self) -> Option<(String, String)> {
        self.conn
            .query_row(
                "SELECT recovery_id, recovery_account FROM cloud_state
                  WHERE id = 1 AND phase = 'paired' AND recovery_id IS NOT NULL",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok()
    }

    pub fn set_recovery(&mut self, open: Option<(&str, &str)>) -> Result<(), StoreError> {
        self.replace(
            "UPDATE cloud_state SET recovery_id=?1, recovery_account=?2 WHERE id=1",
            params![open.map(|o| o.0), open.map(|o| o.1)],
        )
    }

    pub fn retired_keys(&self) -> Vec<String> {
        let read = || -> rusqlite::Result<Vec<String>> {
            self.conn
                .prepare("SELECT key_name FROM retired_keys")?
                .query_map([], |r| r.get(0))?
                .collect()
        };
        read().unwrap_or_default()
    }

    /// Anahtar oluşturulmadan önce yazılır: süreç arada ölürse sahipsiz kalmaz.
    pub fn retire_key(&mut self, name: &str) -> Result<(), StoreError> {
        self.replace(
            "INSERT OR IGNORE INTO retired_keys (key_name) VALUES (?1)",
            [name],
        )
    }

    pub fn forget_key(&mut self, name: &str) -> Result<(), StoreError> {
        self.replace("DELETE FROM retired_keys WHERE key_name = ?1", [name])
    }

    fn replace<P: rusqlite::Params>(&mut self, sql: &str, p: P) -> Result<(), StoreError> {
        self.conn.execute(sql, p).map(|_| ()).map_err(|_| WRITE)
    }
}
