//! CI yardımcı aracı (P1.E.3): sentetik v2 veritabanı üretir ve özetini yazar.
//! Ürünün parçası değildir; yayımlanan paketlere girmez.
//!
//!   p1e3_fixture make <klasör>    v1 örneği → v2 geçişi → etkin kısıtlama kaydı
//!   p1e3_fixture digest <dosya>   sürüm, içerik karması, dosya karması, kayıt, bütünlük

use restriction::{
    ApplyRequest, ClockEpoch, RestrictionPolicy, RestrictionReason, TimeSample, TransitionOutcome,
};
use restriction_store::integrity::{content_hash, file_hash, integrity_ok};
use restriction_store::{MigrationOutcome, PersistedMachine, RestrictionStore};
use rusqlite::Connection;
use std::path::Path;
use std::process::ExitCode;

const FIXTURE_V1: &str = include_str!("../tests/fixtures/p1d_v1.sql");

fn digest(path: &Path) -> Result<String, String> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    let version: u32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let record: i64 = conn
        .query_row("SELECT COUNT(*) FROM restriction_state", [], |r| r.get(0))
        .unwrap_or(-1);
    let content = content_hash(&conn, &[]).map_err(|e| e.to_string())?;
    let ok = integrity_ok(&conn).map_err(|e| e.to_string())?;
    drop(conn);
    let file = file_hash(path).map_err(|e| e.to_string())?;
    Ok(format!(
        "user_version={version} content_hash={content} file_hash={file} restriction_rows={record} integrity={}",
        if ok { "ok" } else { "FAILED" }
    ))
}

/// P1.E.5A CI: şema, bütünlük, içerik karması, işaret kaydı ve agent olay sayıları.
fn inspect(path: &Path) -> Result<String, String> {
    let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())?;
    let version: u32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    let ok = integrity_ok(&conn).map_err(|e| e.to_string())?;
    let content = content_hash(&conn, &[]).map_err(|e| e.to_string())?;
    let count = |kind: &str| -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM lifecycle_events WHERE kind = ?1",
            [kind],
            |r| r.get(0),
        )
        .unwrap_or(-1)
    };
    let (starts, stops) = (count("AGENT_START"), count("AGENT_STOP"));
    let ledger = match RestrictionStore::from_connection(conn).load_ledger() {
        Ok(restriction_store::LedgerRead::Missing) => "last_request_id=0 restricted=false".into(),
        Ok(restriction_store::LedgerRead::Record(r)) => format!(
            "last_request_id={} restricted={}",
            r.last_request_id,
            !r.state_json.contains("\"restriction\":null")
        ),
        Ok(restriction_store::LedgerRead::Unreadable { .. }) => {
            "last_request_id=unreadable restricted=unknown".into()
        }
        Err(e) => format!("last_request_id=- restricted=- ledger_error={e:?}"),
    };
    Ok(format!(
        "user_version={version} integrity={} content_hash={content} {ledger} agent_starts={starts} agent_stops={stops}",
        if ok { "ok" } else { "FAILED" }
    ))
}

fn make(dir: &Path) -> Result<String, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("kindora.db");
    if path.exists() {
        return Err(format!("already exists: {}", path.display()));
    }
    let conn = Connection::open(&path).map_err(|e| e.to_string())?;
    let _: String = conn
        .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    conn.execute_batch(FIXTURE_V1).map_err(|e| e.to_string())?;
    conn.close().map_err(|(_, e)| e.to_string())?;

    let mut store = RestrictionStore::open(&path).map_err(|e| e.to_string())?;
    if store.migrate().map_err(|e| e.to_string())? != MigrationOutcome::Migrated {
        return Err("migration did not run".into());
    }
    let now = TimeSample {
        wall_ms: Some(1_793_500_000_000),
        mono_ms: Some(1_000),
        epoch: Some(ClockEpoch(1)),
        resumed_from_suspend: false,
    };
    let (mut pm, _) = PersistedMachine::restore(store, RestrictionPolicy::DEFAULT, &now);
    let t = pm.apply(
        &ApplyRequest {
            reason: RestrictionReason::DevFile,
            request_id: 1,
            duration_secs: Some(1800),
        },
        &now,
    );
    if t.outcome != TransitionOutcome::Applied {
        return Err(format!("apply failed: {:?}", t.outcome));
    }
    pm.into_store().close().map_err(|e| e.to_string())?;
    digest(&path)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [cmd, path] if cmd == "make" => make(Path::new(path)),
        [cmd, path] if cmd == "digest" => digest(Path::new(path)),
        [cmd, db] if cmd == "inspect" => inspect(Path::new(db)),
        _ => Err("usage: p1e3_fixture make <dir> | digest <db> | inspect <db>".into()),
    };
    match result {
        Ok(line) => {
            println!("{line}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
