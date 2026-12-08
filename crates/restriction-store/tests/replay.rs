//! P1.E.5A — tekrar oynatma koruması ve geçiş öncesi yedek (ADR-0016 §16).
//!
//! Gerçek SQLite dosyalarıyla, benzetimli saatle çalışır. Agent süreci, DEV
//! dosyası ve Windows güvenliği burada yoktur.

use restriction::*;
use restriction_store::integrity::{content_hash, integrity_ok};
use restriction_store::*;
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const FIXTURE_V1: &str = include_str!("fixtures/p1d_v1.sql");
const WALL: u64 = 1_793_500_000_000;
const FREE_JSON: &str = r#"{"version":1,"restriction":null}"#;

/// Testin kendi geçici klasörü; düşerken silinir.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "kindora-e5a-{}-{}-{name}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn db(&self) -> PathBuf {
        self.0.join("kindora.db")
    }

    /// Sentetik P1.D v1 veritabanı.
    fn v1(name: &str) -> TempDir {
        let t = TempDir::new(name);
        let conn = Connection::open(t.db()).unwrap();
        conn.execute_batch(FIXTURE_V1).unwrap();
        conn.close().unwrap();
        t
    }

    fn v2(name: &str) -> TempDir {
        let t = TempDir::v1(name);
        let mut store = RestrictionStore::open(&t.db()).unwrap();
        assert_eq!(store.migrate(), Ok(MigrationOutcome::Migrated));
        store.close().unwrap();
        t
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn at(secs: u64, epoch: u64) -> TimeSample {
    TimeSample {
        wall_ms: Some(WALL + secs * 1000),
        mono_ms: Some(1_000 + secs * 1000),
        epoch: Some(ClockEpoch(epoch)),
        resumed_from_suspend: false,
    }
}

fn apply(id: u64, secs: u32) -> ControlSubmission {
    ControlSubmission {
        request_id: id,
        action: ControlAction::Apply {
            duration_secs: secs,
        },
    }
}

fn release(id: u64) -> ControlSubmission {
    ControlSubmission {
        request_id: id,
        action: ControlAction::Release,
    }
}

fn open(path: &Path, now: &TimeSample) -> (PersistedMachine, RestrictionTransition) {
    PersistedMachine::restore(
        RestrictionStore::open(path).unwrap(),
        RestrictionPolicy::DEFAULT,
        now,
    )
}

fn outcome(o: SubmitOutcome) -> TransitionOutcome {
    match o {
        SubmitOutcome::Processed(t) => t.outcome,
        other => panic!("işlenmiş istek bekleniyordu: {other:?}"),
    }
}

fn ledger(path: &Path) -> LedgerRecord {
    let conn =
        Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    match RestrictionStore::from_connection(conn).load_ledger() {
        Ok(LedgerRead::Record(r)) => r,
        other => panic!("kayıt bekleniyordu: {other:?}"),
    }
}

fn remaining_ms(pm: &PersistedMachine, now: &TimeSample) -> u64 {
    match pm.machine().snapshot(now).state {
        SnapshotState::Restricted { remaining_ms, .. } => remaining_ms,
        SnapshotState::Free => panic!("kısıtlama bekleniyordu"),
    }
}

#[test]
fn first_valid_apply_is_accepted_and_the_same_request_is_applied_only_once() {
    let t = TempDir::v2("first");
    let (mut pm, _) = open(&t.db(), &at(0, 1));
    assert_eq!(pm.last_request_id(), 0);
    assert_eq!(
        outcome(pm.submit(&apply(42, 600), &at(0, 1))),
        TransitionOutcome::Applied
    );
    assert_eq!(pm.last_request_id(), 42);
    assert_eq!(remaining_ms(&pm, &at(0, 1)), 600_000);

    // Dosya yerinde kalır ve her yoklamada yeniden okunur: süre uzamaz.
    for secs in (5..600).step_by(5) {
        assert_eq!(pm.tick(&at(secs, 1)).outcome, TransitionOutcome::Continued);
        assert_eq!(
            pm.submit(&apply(42, 600), &at(secs, 1)),
            SubmitOutcome::Replayed {
                last_request_id: 42
            }
        );
        assert_eq!(remaining_ms(&pm, &at(secs, 1)), 600_000 - secs * 1000);
    }
    let record = ledger(&t.db());
    assert_eq!(record.last_request_id, 42);
    assert!(record.state_json.contains("\"request_id\":42"));
}

#[test]
fn the_same_file_does_not_restart_the_restriction_after_it_expired() {
    // Görevdeki senaryo: 42 uygulandı → süre doldu → kayıt temizlendi → dosya
    // değişmeden yerinde → agent yeniden okudu → kısıtlama BAŞLAMAMALI.
    let t = TempDir::v2("expired");
    let (mut pm, _) = open(&t.db(), &at(0, 1));
    assert_eq!(
        outcome(pm.submit(&apply(42, 60), &at(0, 1))),
        TransitionOutcome::Applied
    );
    assert_eq!(
        pm.tick(&at(60, 1)).outcome,
        TransitionOutcome::Released(ReleaseReason::Expired)
    );
    // Etkin kısıtlama kaydı temizlendi; tekrar oynatma kaydı korundu.
    assert_eq!(
        ledger(&t.db()),
        LedgerRecord {
            last_request_id: 42,
            state_json: FREE_JSON.into()
        }
    );
    for secs in [61u64, 65, 120, 3_600, 86_400] {
        assert_eq!(
            pm.submit(&apply(42, 60), &at(secs, 1)),
            SubmitOutcome::Replayed {
                last_request_id: 42
            }
        );
        assert!(!pm.machine().is_restricted(), "{secs}");
        assert_eq!(pm.tick(&at(secs, 1)).outcome, TransitionOutcome::Unchanged);
    }
}

#[test]
fn processed_requests_survive_an_agent_restart() {
    let t = TempDir::v2("restart");
    {
        let (mut pm, _) = open(&t.db(), &at(0, 1));
        assert_eq!(
            outcome(pm.submit(&apply(42, 600), &at(0, 1))),
            TransitionOutcome::Applied
        );
        pm.into_store().close().unwrap();
    }
    // Yeni süreç = yeni dönem: süren kısıtlama kalkar, işaret kalır.
    let (mut pm, t0) = open(&t.db(), &at(30, 2));
    assert_eq!(
        t0.outcome,
        TransitionOutcome::Released(ReleaseReason::EpochChanged)
    );
    assert_eq!(pm.last_request_id(), 42);
    assert_eq!(
        ledger(&t.db()),
        LedgerRecord {
            last_request_id: 42,
            state_json: FREE_JSON.into()
        }
    );
    // Eski dosya hâlâ yerinde; silinip aynı içerikle yeniden oluşturulsa da aynı
    // kimliktir: uygulanmaz.
    for _ in 0..3 {
        assert_eq!(
            pm.submit(&apply(42, 600), &at(31, 2)),
            SubmitOutcome::Replayed {
                last_request_id: 42
            }
        );
    }
    assert!(!pm.machine().is_restricted());
    pm.into_store().close().unwrap();

    // Bir yeniden başlatma daha: sonuç aynı.
    let (mut pm, t1) = open(&t.db(), &at(60, 3));
    assert_eq!(t1.outcome, TransitionOutcome::Unchanged);
    assert_eq!(
        pm.submit(&apply(42, 600), &at(61, 3)),
        SubmitOutcome::Replayed {
            last_request_id: 42
        }
    );
}

#[test]
fn older_ids_are_refused_and_a_newer_id_is_accepted() {
    let t = TempDir::v2("order");
    let (mut pm, _) = open(&t.db(), &at(0, 1));
    assert_eq!(
        outcome(pm.submit(&apply(100, 60), &at(0, 1))),
        TransitionOutcome::Applied
    );
    assert_eq!(
        pm.tick(&at(60, 1)).outcome,
        TransitionOutcome::Released(ReleaseReason::Expired)
    );
    for old in [1u64, 42, 99, 100] {
        for s in [apply(old, 1800), release(old)] {
            assert_eq!(
                pm.submit(&s, &at(61, 1)),
                SubmitOutcome::Replayed {
                    last_request_id: 100
                },
                "{old}"
            );
        }
    }
    assert!(!pm.machine().is_restricted());
    assert_eq!(pm.last_request_id(), 100);

    assert_eq!(
        outcome(pm.submit(&apply(101, 120), &at(62, 1))),
        TransitionOutcome::Applied
    );
    assert_eq!(remaining_ms(&pm, &at(62, 1)), 120_000);
    assert_eq!(ledger(&t.db()).last_request_id, 101);
}

#[test]
fn a_request_rejected_while_restricted_is_consumed_and_cannot_extend_later() {
    let t = TempDir::v2("consume");
    let (mut pm, _) = open(&t.db(), &at(0, 1));
    assert_eq!(
        outcome(pm.submit(&apply(1, 60), &at(0, 1))),
        TransitionOutcome::Applied
    );
    // Sürerken daha uzun, yeni kimlikli istek: reddedilir, süre değişmez.
    assert_eq!(
        outcome(pm.submit(&apply(2, 1800), &at(10, 1))),
        TransitionOutcome::ApplyRejected(RejectReason::AlreadyRestricted)
    );
    assert_eq!(remaining_ms(&pm, &at(10, 1)), 50_000);
    assert_eq!(pm.last_request_id(), 2);
    assert_eq!(ledger(&t.db()).last_request_id, 2);
    assert_eq!(
        pm.tick(&at(60, 1)).outcome,
        TransitionOutcome::Released(ReleaseReason::Expired)
    );
    // İlk kısıtlama bitince aynı dosya art arda ikinci bir kısıtlama başlatamaz.
    assert_eq!(
        pm.submit(&apply(2, 1800), &at(61, 1)),
        SubmitOutcome::Replayed { last_request_id: 2 }
    );
    assert!(!pm.machine().is_restricted());
}

#[test]
fn release_requests_are_replay_protected_and_repeating_them_is_safe() {
    let t = TempDir::v2("release");
    let (mut pm, _) = open(&t.db(), &at(0, 1));
    // Kısıtlama yokken serbest bırakma: etkisiz ama kimlik tüketilir.
    assert_eq!(
        outcome(pm.submit(&release(5), &at(0, 1))),
        TransitionOutcome::NotRestricted
    );
    assert_eq!(ledger(&t.db()).last_request_id, 5);
    assert_eq!(
        outcome(pm.submit(&apply(6, 600), &at(1, 1))),
        TransitionOutcome::Applied
    );
    assert_eq!(
        outcome(pm.submit(&release(7), &at(20, 1))),
        TransitionOutcome::Released(ReleaseReason::AdminRelease)
    );
    for secs in 21..30 {
        assert_eq!(
            pm.submit(&release(7), &at(secs, 1)),
            SubmitOutcome::Replayed { last_request_id: 7 }
        );
    }
    // Eski "apply" dosyası geri konsa da uygulanmaz; eski "release" yeni bir
    // kısıtlamayı kaldıramaz.
    assert_eq!(
        pm.submit(&apply(6, 600), &at(30, 1)),
        SubmitOutcome::Replayed { last_request_id: 7 }
    );
    assert_eq!(
        outcome(pm.submit(&apply(8, 600), &at(31, 1))),
        TransitionOutcome::Applied
    );
    assert_eq!(
        pm.submit(&release(7), &at(32, 1)),
        SubmitOutcome::Replayed { last_request_id: 8 }
    );
    assert!(pm.machine().is_restricted());
    assert_eq!(
        ledger(&t.db()),
        LedgerRecord {
            last_request_id: 8,
            state_json: pm.machine().to_json()
        }
    );
}

#[test]
fn a_write_failure_never_lets_the_request_be_applied_again_in_this_process() {
    let t = TempDir::v2("write-fail");
    let conn = Connection::open(t.db()).unwrap();
    conn.busy_timeout(std::time::Duration::from_millis(50))
        .unwrap();
    let (mut pm, _) = PersistedMachine::restore(
        RestrictionStore::from_connection(conn),
        RestrictionPolicy::DEFAULT,
        &at(0, 1),
    );
    // Başka bir bağlantı yazma kilidini tutuyor: kayıt yazılamaz.
    let blocker = Connection::open(t.db()).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE;").unwrap();

    let first = pm.submit(&apply(42, 600), &at(0, 1));
    match first {
        SubmitOutcome::Processed(tr) => {
            // Kalıcı olmayan kısıtlama sürdürülmez.
            assert_eq!(
                tr.outcome,
                TransitionOutcome::Released(ReleaseReason::StorageRecovered)
            );
        }
        other => panic!("{other:?}"),
    }
    assert!(!pm.machine().is_restricted());
    assert!(pm.storage_dirty());
    // Depo hâlâ yazılamıyor; dosya yerinde: istek tekrar tekrar gelir ama bir
    // daha uygulanmaz. Toplam kısıtlı kalınan süre sıfırdır, uzamaz.
    for secs in 1..20 {
        assert_eq!(
            pm.submit(&apply(42, 600), &at(secs, 1)),
            SubmitOutcome::Replayed {
                last_request_id: 42
            }
        );
        assert_eq!(pm.tick(&at(secs, 1)).outcome, TransitionOutcome::Unchanged);
        assert!(!pm.machine().is_restricted());
    }
    // Kilit kalkınca işaret ve serbest durum yazılır.
    blocker.execute_batch("ROLLBACK;").unwrap();
    pm.tick(&at(20, 1));
    assert!(!pm.storage_dirty());
    assert_eq!(
        ledger(&t.db()),
        LedgerRecord {
            last_request_id: 42,
            state_json: FREE_JSON.into()
        }
    );
}

#[test]
fn a_failed_release_write_cannot_bring_the_restriction_back_or_extend_it() {
    let t = TempDir::v2("release-fail");
    let conn = Connection::open(t.db()).unwrap();
    conn.busy_timeout(std::time::Duration::from_millis(50))
        .unwrap();
    let (mut pm, _) = PersistedMachine::restore(
        RestrictionStore::from_connection(conn),
        RestrictionPolicy::DEFAULT,
        &at(0, 1),
    );
    assert_eq!(
        outcome(pm.submit(&apply(42, 60), &at(0, 1))),
        TransitionOutcome::Applied
    );
    let blocker = Connection::open(t.db()).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE;").unwrap();
    // Süre doldu ama serbest durum yazılamadı.
    assert_eq!(
        pm.tick(&at(60, 1)).outcome,
        TransitionOutcome::Released(ReleaseReason::Expired)
    );
    assert!(pm.storage_dirty() && !pm.machine().is_restricted());
    // Diskte hâlâ etkin kayıt var; işaret, uygulama anında yazıldığı için oradadır.
    blocker.execute_batch("ROLLBACK;").unwrap();
    let on_disk = ledger(&t.db());
    assert_eq!(on_disk.last_request_id, 42);
    assert!(on_disk.state_json.contains("\"request_id\":42"));
    assert_eq!(
        pm.submit(&apply(42, 60), &at(61, 1)),
        SubmitOutcome::Replayed {
            last_request_id: 42
        }
    );
    drop(pm);

    // Süreç bu hâlde çökerse: yeni dönem eski kaydı serbest bırakır ve aynı
    // istek yine uygulanmaz.
    let (mut pm, t0) = open(&t.db(), &at(70, 2));
    assert_eq!(
        t0.outcome,
        TransitionOutcome::Released(ReleaseReason::EpochChanged)
    );
    assert_eq!(
        pm.submit(&apply(42, 60), &at(71, 2)),
        SubmitOutcome::Replayed {
            last_request_id: 42
        }
    );
    assert!(!pm.machine().is_restricted());
}

#[test]
fn mark_and_state_are_written_in_one_row_and_one_transaction() {
    let t = TempDir::v2("atomic");
    let (mut pm, _) = open(&t.db(), &at(0, 1));
    pm.submit(&apply(9, 300), &at(0, 1));
    let conn =
        Connection::open_with_flags(t.db(), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM restriction_state", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 1);
    let (version, json): (u32, String) = conn
        .query_row(
            "SELECT state_version, state_json FROM restriction_state WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(version, LEDGER_RECORD_VERSION);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["version"], 2);
    assert_eq!(v["last_request_id"], 9);
    assert_eq!(v["state"].as_str().unwrap(), pm.machine().to_json());
    // SQL şeması değişmedi: sürüm 2, tek ek tablo.
    let user_version: u32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(user_version, SCHEMA_V2);
}

#[test]
fn an_unreadable_record_refuses_every_request_and_is_not_overwritten() {
    for (version, json) in [
        (2u32, "{ not json".to_string()),
        (2, r#"{"version":2,"last_request_id":5}"#.to_string()),
        (
            2,
            r#"{"version":2,"last_request_id":5,"state":"{}","extra":1}"#.to_string(),
        ),
        (
            2,
            r#"{"version":3,"last_request_id":5,"state":"{}"}"#.to_string(),
        ),
        (
            2,
            r#"{"version":2,"last_request_id":-1,"state":"{}"}"#.to_string(),
        ),
        (9, FREE_JSON.to_string()),
    ] {
        let t = TempDir::v2("unreadable");
        let conn = Connection::open(t.db()).unwrap();
        conn.execute(
            "INSERT INTO restriction_state (id, state_version, state_json, updated_wall_ms)
             VALUES (1, ?1, ?2, 0)",
            rusqlite::params![version, json],
        )
        .unwrap();
        conn.close().unwrap();

        let (mut pm, _) = open(&t.db(), &at(0, 1));
        assert!(!pm.ledger_readable(), "{json}");
        assert!(!pm.machine().is_restricted());
        for id in [1u64, 6, u64::MAX] {
            assert_eq!(
                pm.submit(&apply(id, 60), &at(1, 1)),
                SubmitOutcome::LedgerUnavailable,
                "{json}"
            );
        }
        pm.tick(&at(2, 1));
        let raw = pm.store().load().unwrap().unwrap();
        assert_eq!((raw.state_version, raw.state_json), (version, json));
    }

    // Geçerli zarf, içindeki çekirdek kaydı bozuk: işaret okunur ve korunur,
    // kısıtlama üretilmez.
    let t = TempDir::v2("inner-corrupt");
    let conn = Connection::open(t.db()).unwrap();
    conn.execute(
        "INSERT INTO restriction_state (id, state_version, state_json, updated_wall_ms)
         VALUES (1, 2, ?1, 0)",
        [r#"{"version":2,"last_request_id":77,"state":"{ broken"}"#],
    )
    .unwrap();
    conn.close().unwrap();
    let (mut pm, t0) = open(&t.db(), &at(0, 1));
    assert_eq!(
        t0.outcome,
        TransitionOutcome::Released(ReleaseReason::InvalidSerializedState)
    );
    assert!(pm.ledger_readable() && !pm.machine().is_restricted());
    assert_eq!(pm.last_request_id(), 77);
    assert_eq!(
        pm.submit(&apply(77, 60), &at(1, 1)),
        SubmitOutcome::Replayed {
            last_request_id: 77
        }
    );
    assert_eq!(
        ledger(&t.db()),
        LedgerRecord {
            last_request_id: 77,
            state_json: FREE_JSON.into()
        }
    );
}

#[test]
fn v1_database_refuses_requests_until_it_is_migrated() {
    let t = TempDir::v1("not-migrated");
    let (mut pm, _) = open(&t.db(), &at(0, 1));
    assert!(!pm.ledger_readable());
    assert_eq!(
        pm.submit(&apply(1, 60), &at(0, 1)),
        SubmitOutcome::LedgerUnavailable
    );
    assert!(!pm.machine().is_restricted());
}

#[test]
fn backup_is_a_verified_consistent_snapshot_including_wal_content() {
    let t = TempDir::v1("backup");
    // WAL'da duran, ana dosyaya henüz yazılmamış veri: düz dosya kopyası bunu
    // kaçırırdı.
    let writer = Connection::open(t.db()).unwrap();
    let _: String = writer
        .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
        .unwrap();
    writer
        .execute_batch("PRAGMA wal_autocheckpoint=0;")
        .unwrap();
    writer
        .execute(
            "INSERT INTO lifecycle_events (wall_ms, run_id, kind, detail)
             VALUES (?1, 'wal-only', 'AGENT_START', 'only in wal')",
            [WALL as i64],
        )
        .unwrap();
    let wal = t.0.join("kindora.db-wal");
    assert!(std::fs::metadata(&wal)
        .map(|m| m.len() > 0)
        .unwrap_or(false));

    let store = RestrictionStore::open(&t.db()).unwrap();
    let source_hash = content_hash(store.connection(), &[]).unwrap();
    let target = t.0.join("kindora.db.pre-v2.bak");
    let info = store.backup_v1(&target).unwrap();
    assert_eq!(info.path, target);
    assert_eq!(info.content_hash, source_hash);

    let copy =
        Connection::open_with_flags(&target, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert!(integrity_ok(&copy).unwrap());
    assert_eq!(content_hash(&copy, &[]).unwrap(), source_hash);
    let version: u32 = copy
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_V1);
    let wal_rows: i64 = copy
        .query_row(
            "SELECT COUNT(*) FROM lifecycle_events WHERE run_id = 'wal-only'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(wal_rows, 1, "yedek WAL içeriğini de taşımalı");
    drop(copy);

    // Yedek bağımsızdır: geçişten sonra da v1 olarak kalır.
    drop(writer);
    let mut store = store;
    assert_eq!(store.migrate(), Ok(MigrationOutcome::Migrated));
    assert_eq!(
        content_hash(store.connection(), &[RESTRICTION_TABLE]).unwrap(),
        source_hash,
        "geçiş v1 verisini değiştirmemeli"
    );
    let copy =
        Connection::open_with_flags(&target, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(content_hash(&copy, &[]).unwrap(), source_hash);
}

#[test]
fn backup_failures_leave_no_partial_file_and_do_not_touch_the_source() {
    let t = TempDir::v1("backup-fail");
    let store = RestrictionStore::open(&t.db()).unwrap();
    let before = content_hash(store.connection(), &[]).unwrap();

    // Hedef klasör yok.
    let missing = t.0.join("no-such-dir").join("x.bak");
    assert!(matches!(
        store.backup_v1(&missing),
        Err(StoreError::Backup(_))
    ));
    assert!(!missing.exists());

    // Hedef zaten var: üzerine yazılmaz.
    let existing = t.0.join("existing.bak");
    std::fs::write(&existing, b"keep me").unwrap();
    assert!(matches!(
        store.backup_v1(&existing),
        Err(StoreError::Backup(_))
    ));
    assert_eq!(std::fs::read(&existing).unwrap(), b"keep me");

    assert_eq!(content_hash(store.connection(), &[]).unwrap(), before);
    assert_eq!(store.schema_version(), Ok(SCHEMA_V1));

    // v2 veritabanı "v1 yedeği" olarak alınmaz.
    let t2 = TempDir::v2("backup-v2");
    let store = RestrictionStore::open(&t2.db()).unwrap();
    let target = t2.0.join("v2.bak");
    assert!(matches!(
        store.backup_v1(&target),
        Err(StoreError::Backup(_))
    ));
    assert!(!target.exists());
}
