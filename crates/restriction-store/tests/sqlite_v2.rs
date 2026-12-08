//! P1.E.3 — SQLite v2 geçişi ve kısıtlama kalıcılığı (görev listesi 1–18).
//!
//! "Eski sürüm" olarak agent'ın bugünkü deposu (`screen_time::store::Store`)
//! kullanılır: bu kod P1.C'den beri değişmedi ve yayımlanan P1.D ikilisindeki
//! depo koduyla aynıdır. Yayımlanmış P1.D ikilisinin kendisi Windows CI'da
//! ayrıca denenir (`ci/p1e3-old-binary-v2.ps1`).
//!
//! Veriler sentetiktir; gerçek kullanım kaydı içermez.

use restriction::*;
use restriction_store::integrity::{
    content_dump, content_hash, file_hash, integrity_ok, schema_objects, table_names,
};
use restriction_store::*;
use rusqlite::Connection;
use screen_time::calendar::LocalDate;
use screen_time::store::{Store, DB_FILE_NAME};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

const FIXTURE_V1: &str = include_str!("fixtures/p1d_v1.sql");
const WALL: u64 = 1_793_500_000_000;

fn temp_dir(name: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "kd-rs-{}-{}-{name}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Agent deposuyla aynı günlük ayarlarıyla v1 örnek veritabanı oluşturur.
fn fixture_db(name: &str) -> PathBuf {
    let path = temp_dir(name).join(DB_FILE_NAME);
    let conn = Connection::open(&path).unwrap();
    let _: String = conn
        .query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))
        .unwrap();
    conn.execute_batch(FIXTURE_V1).unwrap();
    checkpoint_and_close(conn);
    path
}

fn checkpoint_and_close(conn: Connection) {
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    conn.close().unwrap();
}

fn read_only(path: &Path) -> Connection {
    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn migrated(name: &str) -> PathBuf {
    let path = fixture_db(name);
    let mut store = RestrictionStore::open(&path).unwrap();
    assert_eq!(store.migrate(), Ok(MigrationOutcome::Migrated));
    store.close().unwrap();
    path
}

fn at(wall_offset_secs: u64, mono_ms: u64, epoch: u64) -> TimeSample {
    TimeSample {
        wall_ms: Some(WALL + wall_offset_secs * 1000),
        mono_ms: Some(mono_ms),
        epoch: Some(ClockEpoch(epoch)),
        resumed_from_suspend: false,
    }
}

fn request(id: u64) -> ApplyRequest {
    ApplyRequest {
        reason: RestrictionReason::DevFile,
        request_id: id,
        duration_secs: None,
    }
}

fn released(t: &RestrictionTransition) -> ReleaseReason {
    match t.outcome {
        TransitionOutcome::Released(r) => r,
        other => panic!("serbest bırakma bekleniyordu: {other:?}"),
    }
}

/// Dönem 1'de uygulanmış ve kaydedilmiş etkin kısıtlama içeren v2 veritabanı.
fn with_active_record(name: &str) -> PathBuf {
    let path = migrated(name);
    let store = RestrictionStore::open(&path).unwrap();
    let (mut pm, t) =
        PersistedMachine::restore(store, RestrictionPolicy::DEFAULT, &at(0, 1_000, 1));
    assert_eq!(t.outcome, TransitionOutcome::Unchanged);
    assert_eq!(
        pm.apply(&request(1), &at(0, 1_000, 1)).outcome,
        TransitionOutcome::Applied
    );
    assert_eq!(
        pm.tick(&at(60, 61_000, 1)).outcome,
        TransitionOutcome::Continued
    );
    assert!(pm.checkpoint(&at(60, 61_000, 1)).is_none());
    assert!(pm.machine().is_restricted() && !pm.storage_dirty());
    pm.into_store().close().unwrap();
    path
}

const FREE_JSON: &str = r#"{"version":1,"restriction":null}"#;

/// Depodaki satır: serbest durum + verilen yüksek su işareti.
fn free_ledger(last_request_id: u64) -> Result<LedgerRead, StoreError> {
    Ok(LedgerRead::Record(LedgerRecord {
        last_request_id,
        state_json: FREE_JSON.into(),
    }))
}

fn raw_record(path: &Path) -> Option<StoredRecord> {
    RestrictionStore::from_connection(read_only(path))
        .load()
        .unwrap()
}

/// Ham satır yazar (çekirdeği atlayarak): bozuk/yarım kayıt benzetimi.
fn write_raw(path: &Path, state_version: u32, json: &str) {
    let conn = Connection::open(path).unwrap();
    conn.execute(
        "INSERT INTO restriction_state (id, state_version, state_json, updated_wall_ms)
         VALUES (1, ?1, ?2, 0)
         ON CONFLICT(id) DO UPDATE SET state_version = excluded.state_version,
             state_json = excluded.state_json",
        rusqlite::params![state_version, json],
    )
    .unwrap();
    checkpoint_and_close(conn);
}

#[test]
fn t00_fixture_is_the_real_v1_schema_and_readable_by_the_agent_store() {
    // Gerçek depo kodunun oluşturduğu şema ile örnek veritabanının şeması aynı.
    let real_dir = temp_dir("real-v1");
    drop(Store::open(Some(&real_dir), "schema-check", WALL));
    let real = read_only(&real_dir.join(DB_FILE_NAME));
    let path = fixture_db("fixture-v1");
    let fixture = read_only(&path);
    assert_eq!(
        schema_objects(&fixture).unwrap(),
        schema_objects(&real).unwrap()
    );
    assert_eq!(table_names(&fixture).unwrap(), V1_TABLES);
    let version: u32 = fixture
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_V1);
    assert!(integrity_ok(&fixture).unwrap());
    drop(fixture);

    // Agent deposu örnek veritabanını kalıcı olarak açar ve değerleri okur.
    let store = Store::open(path.parent(), "fixture-read", WALL);
    assert!(store.info().persistent && !store.info().recovered);
    let day = store.load_day(LocalDate::parse("2026-10-29").unwrap());
    assert_eq!(
        (
            day.active_ms,
            day.idle_ms,
            day.locked_ms,
            day.suspended_ms,
            day.unknown_ms
        ),
        (7_200_000, 2_400_000, 152_000, 3_600_000, 41_000)
    );
    assert_eq!(store.load_policy().unwrap().policy.version, 2);
    assert!(store.load_break().is_some());
    assert_eq!(store.count_segments(), 8);
}

#[test]
fn t01_to_t04_migration_keeps_every_v1_table_row_and_hash() {
    let path = fixture_db("migrate");
    let before = read_only(&path);
    let dump_before = content_dump(&before, &[]).unwrap();
    let hash_before = content_hash(&before, &[]).unwrap();
    let schema_before = schema_objects(&before).unwrap();
    drop(before);
    assert!(
        dump_before.len() > 5 + 4 + 8 + 1 + 1 + 7 - 1,
        "örnek veri boş olmamalı"
    );

    let mut store = RestrictionStore::open(&path).unwrap();
    assert_eq!(store.schema_version(), Ok(SCHEMA_V1));
    assert_eq!(store.load(), Err(StoreError::NotMigrated));
    assert_eq!(store.migrate(), Ok(MigrationOutcome::Migrated)); // 1
    assert_eq!(store.schema_version(), Ok(SCHEMA_V2));
    assert_eq!(store.load(), Ok(None));
    store.close().unwrap();

    let after = read_only(&path);
    // 2: bütün v1 tabloları duruyor, yalnız bir tablo eklendi.
    let mut expected_tables: Vec<String> = V1_TABLES.iter().map(|t| t.to_string()).collect();
    expected_tables.push(RESTRICTION_TABLE.to_string());
    expected_tables.sort();
    assert_eq!(table_names(&after).unwrap(), expected_tables);
    let schema_after = schema_objects(&after).unwrap();
    for object in &schema_before {
        assert!(
            schema_after.contains(object),
            "v1 nesnesi değişti: {object}"
        );
    }
    assert_eq!(schema_after.len(), schema_before.len() + 1);
    // 3: bütün v1 satır içerikleri birebir aynı.
    assert_eq!(
        content_dump(&after, &[RESTRICTION_TABLE]).unwrap(),
        dump_before
    );
    // 4: içerik karması tutarlı.
    assert_eq!(
        content_hash(&after, &[RESTRICTION_TABLE]).unwrap(),
        hash_before
    );
    assert!(integrity_ok(&after).unwrap());
    let fk: i64 = after
        .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(fk, 0);
    eprintln!(
        "MEASURE p1e3_v1_content_hash={hash_before} rows={}",
        dump_before.len()
    );
}

#[test]
fn t05_failure_in_the_middle_of_migration_leaves_v1_untouched() {
    for step in [
        MigrationStep::AfterCreateTable,
        MigrationStep::AfterSetVersion,
    ] {
        let path = fixture_db("fault");
        let bytes_before = file_hash(&path).unwrap();
        let dump_before = content_dump(&read_only(&path), &[]).unwrap();

        let mut store = RestrictionStore::open(&path).unwrap();
        assert_eq!(
            store.migrate_with_fault(Some(step)),
            Err(StoreError::InjectedFault(step))
        );
        // Aynı bağlantıda da geri alınmış: tablo yok, sürüm 1.
        assert_eq!(store.schema_version(), Ok(SCHEMA_V1));
        assert_eq!(store.load(), Err(StoreError::NotMigrated));
        store.close().unwrap();

        let conn = read_only(&path);
        assert_eq!(table_names(&conn).unwrap(), V1_TABLES, "{step:?}");
        assert_eq!(content_dump(&conn, &[]).unwrap(), dump_before, "{step:?}");
        assert!(integrity_ok(&conn).unwrap());
        drop(conn);
        assert_eq!(
            file_hash(&path).unwrap(),
            bytes_before,
            "{step:?}: dosya değişti"
        );

        // v1 hâlâ agent deposu tarafından kalıcı olarak açılabiliyor …
        let agent = Store::open(path.parent(), "after-fault", WALL);
        assert!(agent.info().persistent && agent.info().schema_version == 1);
        drop(agent);
        // … ve geçiş sonradan başarıyla yapılabiliyor.
        let mut store = RestrictionStore::open(&path).unwrap();
        assert_eq!(store.migrate(), Ok(MigrationOutcome::Migrated));
    }

    // Gerçek bir SQLite hatası (ad çakışması) da her şeyi geri alır.
    let path = fixture_db("conflict");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch("CREATE VIEW restriction_state AS SELECT 1 AS id;")
        .unwrap();
    checkpoint_and_close(conn);
    let mut store = RestrictionStore::open(&path).unwrap();
    assert!(matches!(store.migrate(), Err(StoreError::Sqlite(_))));
    assert_eq!(store.schema_version(), Ok(SCHEMA_V1));

    // Eksik v1 tablosu: geçiş yapılmaz, hiçbir şey eklenmez.
    let path = fixture_db("missing-table");
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch("DROP TABLE break_state;").unwrap();
    checkpoint_and_close(conn);
    let mut store = RestrictionStore::open(&path).unwrap();
    assert!(matches!(
        store.migrate(),
        Err(StoreError::UnexpectedSchema(_))
    ));
    assert_eq!(store.schema_version(), Ok(SCHEMA_V1));
    assert!(!table_names(store.connection())
        .unwrap()
        .contains(&RESTRICTION_TABLE.to_string()));
}

#[test]
fn t06_second_migration_changes_nothing() {
    let path = migrated("twice");
    let bytes = file_hash(&path).unwrap();
    let dump = content_dump(&read_only(&path), &[]).unwrap();
    for _ in 0..3 {
        let mut store = RestrictionStore::open(&path).unwrap();
        assert_eq!(store.migrate(), Ok(MigrationOutcome::AlreadyCurrent));
        assert_eq!(store.schema_version(), Ok(SCHEMA_V2));
        store.close().unwrap();
    }
    assert_eq!(content_dump(&read_only(&path), &[]).unwrap(), dump);
    assert_eq!(
        file_hash(&path).unwrap(),
        bytes,
        "idempotent geçiş dosyayı değiştirdi"
    );

    // Kısıtlama kaydı varken de ikinci geçiş kayda dokunmaz.
    let path = with_active_record("twice-active");
    let record = raw_record(&path);
    let mut store = RestrictionStore::open(&path).unwrap();
    assert_eq!(store.migrate(), Ok(MigrationOutcome::AlreadyCurrent));
    store.close().unwrap();
    assert_eq!(raw_record(&path), record);
}

#[test]
fn t07_t08_t09_corrupt_missing_or_unknown_records_fail_open() {
    let valid = {
        // Çekirdek kaydı (zarfın içindeki metin); P1.E.3 satır biçimi olarak yazılır.
        let path = with_active_record("valid-json");
        match RestrictionStore::from_connection(read_only(&path)).load_ledger() {
            Ok(LedgerRead::Record(r)) => r.state_json,
            other => panic!("{other:?}"),
        }
    };
    let missing_field = {
        let mut v: serde_json::Value = serde_json::from_str(&valid).unwrap();
        v["restriction"]
            .as_object_mut()
            .unwrap()
            .remove("hard_deadline_wall_ms");
        v.to_string()
    };
    let unknown_json_version = valid.replacen("\"version\":1", "\"version\":7", 1);
    let extended = {
        // Kendi içinde tutarsız: son tarih ileri taşınmış.
        let mut v: serde_json::Value = serde_json::from_str(&valid).unwrap();
        let d = v["restriction"]["hard_deadline_wall_ms"].as_u64().unwrap();
        v["restriction"]["hard_deadline_wall_ms"] = serde_json::json!(d + 3_600_000);
        v.to_string()
    };
    let cases: [(&str, u32, &str, ReleaseReason); 7] = [
        (
            "bozuk JSON",
            1,
            "{ not json",
            ReleaseReason::InvalidSerializedState,
        ),
        (
            "yarım yazılmış",
            1,
            &valid[..valid.len() / 2],
            ReleaseReason::InvalidSerializedState,
        ),
        ("boşluk", 1, " ", ReleaseReason::InvalidSerializedState),
        (
            "eksik alan",
            1,
            &missing_field,
            ReleaseReason::InvalidSerializedState,
        ),
        (
            "bilinmeyen kayıt sürümü (JSON)",
            1,
            &unknown_json_version,
            ReleaseReason::UnknownStateVersion,
        ),
        (
            "bilinmeyen kayıt sürümü (satır)",
            7,
            &valid,
            ReleaseReason::UnknownStateVersion,
        ),
        (
            "tutarsız kayıt",
            1,
            &extended,
            ReleaseReason::InconsistentState,
        ),
    ];
    for (what, row_version, json, reason) in cases {
        let path = migrated("bad-record");
        write_raw(&path, row_version, json);
        // Kayıt, kısıtlamanın uygulandığı dönemle AYNI dönemde yüklenir: serbest
        // bırakmanın nedeni dönem değil, kaydın kendisidir.
        let store = RestrictionStore::open(&path).unwrap();
        let (pm, t) =
            PersistedMachine::restore(store, RestrictionPolicy::DEFAULT, &at(61, 62_000, 1));
        assert!(!pm.machine().is_restricted(), "{what}");
        assert_eq!(released(&t), reason, "{what}");
        assert!(reason.is_fail_open());
        assert!(!pm.storage_dirty(), "{what}");
        let readable = reason == ReleaseReason::InconsistentState;
        assert_eq!(pm.ledger_readable(), readable, "{what}");
        if readable {
            // Çözümlenebilen ama tutarsız kayıt: serbest durum yazılır, işaret korunur.
            assert_eq!(pm.last_request_id(), 1, "{what}");
            assert_eq!(pm.store().load_ledger(), free_ledger(1), "{what}");
        } else {
            // Çözümlenemeyen kayıt: işaret bilinmez, kaydın üzerine yazılmaz ve
            // hiçbir istek kabul edilmez (P1.E.5A).
            let raw = pm.store().load().unwrap().unwrap();
            assert_eq!(
                (raw.state_version, raw.state_json.as_str()),
                (row_version, json)
            );
        }
        let mut pm = pm;
        let submitted = pm.submit(
            &ControlSubmission {
                request_id: 99,
                action: ControlAction::Apply { duration_secs: 60 },
            },
            &at(61, 62_000, 1),
        );
        if readable {
            assert!(matches!(submitted, SubmitOutcome::Processed(_)), "{what}");
            pm.release(ExternalRelease::Admin, &at(61, 62_000, 1));
        } else {
            assert_eq!(submitted, SubmitOutcome::LedgerUnavailable, "{what}");
        }
        assert!(readable || !pm.machine().is_restricted(), "{what}");
        pm.into_store().close().unwrap();
        // Yeniden yükleme hiçbir durumda kısıtlama üretmez.
        let store = RestrictionStore::open(&path).unwrap();
        let (pm, t) =
            PersistedMachine::restore(store, RestrictionPolicy::DEFAULT, &at(62, 63_000, 1));
        assert!(!pm.machine().is_restricted(), "{what}");
        if readable {
            assert_eq!(t.outcome, TransitionOutcome::Unchanged, "{what}");
        } else {
            assert_eq!(released(&t), reason, "{what}");
        }
        assert!(!pm.machine().is_restricted());
    }
    // Karşı örnek: geçerli kayıt aynı dönemde sürer (testin kendisi körleşmesin).
    let path = with_active_record("valid-same-epoch");
    let store = RestrictionStore::open(&path).unwrap();
    let (pm, t) = PersistedMachine::restore(store, RestrictionPolicy::DEFAULT, &at(61, 62_000, 1));
    assert!(pm.machine().is_restricted());
    assert_eq!(t.outcome, TransitionOutcome::Continued);
}

#[test]
fn t10_unknown_sqlite_schema_version_is_never_written() {
    for version in [3u32, 99] {
        let path = migrated("newer");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(&format!("PRAGMA user_version = {version};"))
            .unwrap();
        checkpoint_and_close(conn);
        let bytes = file_hash(&path).unwrap();

        let mut store = RestrictionStore::open(&path).unwrap();
        assert_eq!(store.schema_version(), Ok(version));
        assert_eq!(store.migrate(), Err(StoreError::NewerSchema(version)));
        assert_eq!(store.load(), Err(StoreError::NewerSchema(version)));
        let state = RestrictionMachine::new(RestrictionPolicy::DEFAULT).persisted();
        assert_eq!(
            store.save(&state, WALL),
            Err(StoreError::NewerSchema(version))
        );
        assert_eq!(store.clear(), Err(StoreError::NewerSchema(version)));

        // Okunamayan depo ile başlangıç: Free; kısıtlama uygulanırsa yazılamadığı için kalkar.
        let (mut pm, t) =
            PersistedMachine::restore(store, RestrictionPolicy::DEFAULT, &at(0, 1_000, 1));
        assert_eq!(t.outcome, TransitionOutcome::Unchanged);
        assert!(!pm.machine().is_restricted());
        assert_eq!(pm.last_error(), Some(&StoreError::NewerSchema(version)));
        let t = pm.apply(&request(1), &at(0, 1_000, 1));
        assert_eq!(released(&t), ReleaseReason::StorageRecovered);
        assert!(!pm.machine().is_restricted());
        pm.into_store().close().unwrap();
        assert_eq!(
            file_hash(&path).unwrap(),
            bytes,
            "bilinmeyen şemaya yazıldı (v{version})"
        );
    }

    // Şeması hiç oluşturulmamış dosya (v0): tablo eklenmez.
    let path = temp_dir("v0").join(DB_FILE_NAME);
    checkpoint_and_close(Connection::open(&path).unwrap());
    let mut store = RestrictionStore::open(&path).unwrap();
    assert_eq!(store.migrate(), Err(StoreError::NotInitialized));
    assert_eq!(store.load(), Err(StoreError::NotInitialized));
    assert!(table_names(store.connection()).unwrap().is_empty());
    // Olmayan dosya oluşturulmaz.
    let absent = temp_dir("absent").join(DB_FILE_NAME);
    assert!(RestrictionStore::open(&absent).is_err());
    assert!(!absent.exists());
}

#[test]
fn t11_record_updates_are_atomic() {
    let path = with_active_record("atomic");
    let first = raw_record(&path).unwrap();

    // Başka bir bağlantı yazma kilidini tutarken kayıt yazılamaz; eski kayıt aynen kalır.
    let blocker = Connection::open(&path).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let conn = Connection::open(&path).unwrap();
    conn.busy_timeout(std::time::Duration::from_millis(50))
        .unwrap();
    let mut store = RestrictionStore::from_connection(conn);
    let mut machine = RestrictionMachine::new(RestrictionPolicy::DEFAULT);
    machine.apply(&request(99), &at(100, 5_000, 4));
    assert!(matches!(
        store.save(&machine.persisted(), WALL),
        Err(StoreError::Sqlite(_))
    ));
    assert!(matches!(store.clear(), Err(StoreError::Sqlite(_))));
    assert_eq!(
        store.load(),
        Ok(Some(first.clone())),
        "yarım güncelleme görünmemeli"
    );
    blocker.execute_batch("ROLLBACK;").unwrap();

    // Kilit kalkınca güncelleme bütün olarak görünür: tek satır, yeni içerik.
    store.save(&machine.persisted(), WALL + 5).unwrap();
    let second = store.load().unwrap().unwrap();
    assert_ne!(second, first);
    assert_eq!(second.state_json, machine.to_json());
    assert_eq!(second.updated_wall_ms, WALL + 5);
    let rows: i64 = store
        .connection()
        .query_row("SELECT COUNT(*) FROM restriction_state", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 1);

    // Tablo yalnız tek satır kabul eder ve boş/aşırı büyük kaydı reddeder.
    let c = store.connection();
    assert!(c
        .execute("INSERT INTO restriction_state VALUES (2, 1, '{}', 0)", [])
        .is_err());
    assert!(c
        .execute("UPDATE restriction_state SET state_json = ''", [])
        .is_err());
    assert!(c
        .execute(
            "UPDATE restriction_state SET state_json = ?1",
            ["x".repeat(4097)]
        )
        .is_err());
    assert_eq!(store.load().unwrap().unwrap(), second);
}

#[test]
fn t12_clear_is_repeatable() {
    let path = with_active_record("clear");
    let mut store = RestrictionStore::open(&path).unwrap();
    assert_eq!(store.clear(), Ok(true));
    assert_eq!(store.clear(), Ok(false));
    assert_eq!(store.clear(), Ok(false));
    assert_eq!(store.load(), Ok(None));
    // Hiç kayıt yazılmamış v2'de de güvenli.
    let path = migrated("clear-empty");
    let mut store = RestrictionStore::open(&path).unwrap();
    assert_eq!(store.clear(), Ok(false));
    // v1'de (tablo yok) hata verir, hiçbir şeye dokunmaz.
    let path = fixture_db("clear-v1");
    let mut store = RestrictionStore::open(&path).unwrap();
    assert_eq!(store.clear(), Err(StoreError::NotMigrated));
}

#[test]
fn t13_sqlite_write_failures_are_safe() {
    // (a) Kısıtlama uygulanırken kayıt yazılamıyor: kısıtlama sürdürülmez.
    let path = migrated("write-fail-apply");
    let store = RestrictionStore::from_connection(read_only(&path));
    let (mut pm, _) =
        PersistedMachine::restore(store, RestrictionPolicy::DEFAULT, &at(0, 1_000, 1));
    let t = pm.apply(&request(1), &at(0, 1_000, 1));
    assert_eq!(released(&t), ReleaseReason::StorageRecovered);
    assert!(matches!(
        t.events[..],
        [
            RestrictionEvent::Applied { .. },
            RestrictionEvent::Released {
                reason: ReleaseReason::StorageRecovered,
                ..
            }
        ]
    ));
    assert!(!t.state_changed && !pm.machine().is_restricted());
    assert!(matches!(pm.last_error(), Some(StoreError::Sqlite(_))));
    assert_eq!(
        raw_record(&path),
        None,
        "yazılamayan kısıtlama kayıtta olmamalı"
    );

    // (b) Serbest bırakma yazılamıyor: bellekte Free kalır, kayıt kirli işaretlenir.
    let path = with_active_record("write-fail-release");
    let conn = Connection::open(&path).unwrap();
    conn.busy_timeout(std::time::Duration::from_millis(50))
        .unwrap();
    let (mut pm, t) = PersistedMachine::restore(
        RestrictionStore::from_connection(conn),
        RestrictionPolicy::DEFAULT,
        &at(61, 62_000, 1),
    );
    assert_eq!(t.outcome, TransitionOutcome::Continued);
    let blocker = Connection::open(&path).unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE;").unwrap();
    let t = pm.release(ExternalRelease::Admin, &at(62, 63_000, 1));
    assert_eq!(released(&t), ReleaseReason::AdminRelease);
    assert!(!pm.machine().is_restricted(), "bellekteki Free yetkilidir");
    assert!(pm.storage_dirty());
    assert!(matches!(pm.last_error(), Some(StoreError::Sqlite(_))));
    // Depo hâlâ yazılamıyor: sonraki işlemler eski etkin kaydı GERİ GETİRMEZ.
    for i in 0..3 {
        let t = pm.tick(&at(63 + i, 64_000 + i * 1000, 1));
        assert_eq!(t.outcome, TransitionOutcome::Unchanged);
        assert!(!pm.machine().is_restricted() && pm.storage_dirty());
    }
    assert!(raw_record(&path).is_some(), "eski kayıt hâlâ dosyada");

    // Süreç bu hâlde çökerse: yeni dönemde eski kayıt kısıtlama üretmez.
    let (crashed, t) = PersistedMachine::restore(
        RestrictionStore::from_connection(read_only(&path)),
        RestrictionPolicy::DEFAULT,
        &at(70, 500, 2),
    );
    assert_eq!(released(&t), ReleaseReason::EpochChanged);
    assert!(!crashed.machine().is_restricted());

    // Kilit kalkınca ilk işlemde kayıt temizlenir.
    blocker.execute_batch("ROLLBACK;").unwrap();
    pm.tick(&at(80, 81_000, 1));
    assert!(!pm.storage_dirty());
    assert_eq!(pm.store().load_ledger(), free_ledger(1));

    // (c) Düzenli kayıt (checkpoint) yazılamazsa kısıtlama kaldırılır.
    let path = with_active_record("write-fail-checkpoint");
    let (mut pm, _) = PersistedMachine::restore(
        RestrictionStore::from_connection(read_only(&path)),
        RestrictionPolicy::DEFAULT,
        &at(61, 62_000, 1),
    );
    // Salt okunur depoda "devam" kaydı yazılamadı: kısıtlama zaten kalktı.
    assert!(!pm.machine().is_restricted());
    assert!(pm.checkpoint(&at(62, 63_000, 1)).is_none());
}

#[test]
fn t14_new_epoch_releases_and_the_same_record_never_restricts_again() {
    let path = with_active_record("epoch");
    let record = raw_record(&path).unwrap();
    assert_eq!(record.state_version, LEDGER_RECORD_VERSION);
    match RestrictionStore::from_connection(read_only(&path)).load_ledger() {
        Ok(LedgerRead::Record(r)) => {
            assert_eq!(r.last_request_id, 1);
            assert!(r.state_json.contains("\"epoch\":1"));
        }
        other => panic!("{other:?}"),
    }

    // Aynı dönem: sürer (yalnız test kimliğiyle; gerçek agent her süreçte yeni dönem kullanır).
    let (pm, t) = PersistedMachine::restore(
        RestrictionStore::open(&path).unwrap(),
        RestrictionPolicy::DEFAULT,
        &at(61, 62_000, 1),
    );
    assert_eq!(t.outcome, TransitionOutcome::Continued);
    assert!(pm.machine().is_restricted());
    pm.into_store().close().unwrap();

    // Kayıt silinemiyorken (salt okunur) farklı dönemlerle tekrar tekrar yükleme: her seferinde Free.
    for epoch in [2u64, 3, 4, 2] {
        let (pm, t) = PersistedMachine::restore(
            RestrictionStore::from_connection(read_only(&path)),
            RestrictionPolicy::DEFAULT,
            &at(62, 100, epoch),
        );
        assert!(!pm.machine().is_restricted(), "dönem {epoch}");
        assert_eq!(released(&t), ReleaseReason::EpochChanged);
        assert!(pm.storage_dirty(), "kayıt silinemedi ama kısıtlama da yok");
    }
    assert!(raw_record(&path).is_some());

    // Yazılabilir depoda yeni dönem: Free, neden epoch_changed, kayıt silinir.
    let (pm, t) = PersistedMachine::restore(
        RestrictionStore::open(&path).unwrap(),
        RestrictionPolicy::DEFAULT,
        &at(62, 100, 2),
    );
    assert!(!pm.machine().is_restricted());
    assert_eq!(released(&t), ReleaseReason::EpochChanged);
    assert!(matches!(
        t.events[..],
        [RestrictionEvent::Released {
            reason: ReleaseReason::EpochChanged,
            ..
        }]
    ));
    assert!(!pm.storage_dirty());
    // Satır silinmez: serbest durum yazılır, işlenen kimlik (1) korunur.
    assert_eq!(pm.store().load_ledger(), free_ledger(1));
    pm.into_store().close().unwrap();

    // Sonraki yüklemeler: kayıt yok, olay yok, kısıtlama yok.
    for epoch in [2u64, 5] {
        let (pm, t) = PersistedMachine::restore(
            RestrictionStore::open(&path).unwrap(),
            RestrictionPolicy::DEFAULT,
            &at(63, 200, epoch),
        );
        assert_eq!(t.outcome, TransitionOutcome::Unchanged);
        assert!(t.events.is_empty() && !pm.machine().is_restricted());
    }
}

#[test]
fn t15_t16_old_p1d_store_does_not_touch_a_v2_database() {
    let path = with_active_record("old-version");
    let dir = path.parent().unwrap();
    let bytes_before = file_hash(&path).unwrap();
    let dump_before = content_dump(&read_only(&path), &[]).unwrap();
    let record_before = raw_record(&path);

    // Eski sürüm (şema v1 kodu) dosyayı açar: daha yeni şemayı görür, bellek içi çalışır.
    // (P1.E.5A'dan beri güncel depo v2'yi kalıcı açar; burada P1.C/P1.D kodunun
    // davranışı `max_schema = 1` ile sınanır. Yayımlanmış ikili CI'da ayrıca denenir.)
    let mut old = Store::open_supporting(Some(dir), "old-p1d", WALL + 100_000, 1);
    assert!(
        !old.info().persistent,
        "eski sürüm v2 dosyayı kalıcı açmamalı"
    );
    assert_eq!(old.info().schema_version, 2);
    assert!(
        !old.info().recovered,
        "v2 dosya bozuk sayılıp kenara alınmamalı"
    );
    let notes = old.take_startup_notes();
    assert!(
        notes
            .iter()
            .any(|(kind, detail)| *kind == "DB_NEWER_SCHEMA" && detail.contains("found=2")),
        "{notes:?}"
    );
    // Eski sürüm çalışmaya devam eder; yazdıkları belleğe gider, dosyaya değil.
    let day = LocalDate::parse("2026-11-01").unwrap();
    old.flush(
        &[screen_time::engine::Piece {
            day,
            state: ipc_protocol::UsageState::Active,
            start_wall_ms: WALL,
            end_wall_ms: WALL + 30_000,
            ms: 30_000,
        }],
        &[screen_time::engine::LifecycleEvent {
            wall_ms: WALL,
            kind: "AGENT_START",
            detail: "old".into(),
        }],
        &screen_time::breaks::BreakState::default(),
        None,
        WALL,
    )
    .unwrap();
    old.save_policy(
        &screen_time::policy::StoredPolicy {
            policy: screen_time::policy::BUILTIN_DEFAULT,
            source: ipc_protocol::PolicySource::BuiltinDefault,
        },
        WALL,
    )
    .unwrap();
    assert_eq!(
        old.load_day(day).active_ms,
        30_000,
        "eski sürüm bellekte sayıyor"
    );
    // Etki: eski sürüm dosyadaki geçmiş kullanımı GÖRMEZ ve yenisini kalıcı yazmaz.
    assert_eq!(
        old.load_day(LocalDate::parse("2026-10-29").unwrap())
            .active_ms,
        0
    );
    drop(old);

    // 16: dosya içeriği bayt düzeyinde aynı; 15: veritabanı sağlam ve kayıtlar duruyor.
    assert_eq!(
        file_hash(&path).unwrap(),
        bytes_before,
        "eski sürüm dosyayı değiştirdi"
    );
    let after = read_only(&path);
    assert_eq!(content_dump(&after, &[]).unwrap(), dump_before);
    assert!(integrity_ok(&after).unwrap());
    let version: u32 = after
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_V2);
    drop(after);
    assert_eq!(raw_record(&path), record_before);
    let quarantined: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains("corrupt"))
        .collect();
    assert!(quarantined.is_empty(), "v2 dosya kenara alınmamalı");
}

#[test]
fn t17_t18_usage_history_survives_migration_and_restriction_removal() {
    let path = fixture_db("usage");
    let usage = |conn: &Connection| -> Vec<(String, i64, i64, i64, i64, i64)> {
        let mut stmt = conn
            .prepare("SELECT day, active_ms, idle_ms, locked_ms, suspended_ms, unknown_ms FROM daily_usage ORDER BY day")
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        rows
    };
    let before = usage(&read_only(&path));
    assert_eq!(before.len(), 4);
    assert_eq!(
        before[1],
        (
            "2026-10-29".to_string(),
            7_200_000,
            2_400_000,
            152_000,
            3_600_000,
            41_000
        )
    );
    let history = content_dump(&read_only(&path), &[]).unwrap();

    // 17: geçişten sonra kullanım süreleri aynı.
    let mut store = RestrictionStore::open(&path).unwrap();
    store.migrate().unwrap();
    assert_eq!(usage(store.connection()), before);

    // Kısıtlama uygula, ilerlet, kaydet, serbest bırak, sil: geçmişe dokunulmaz.
    let (mut pm, _) =
        PersistedMachine::restore(store, RestrictionPolicy::DEFAULT, &at(0, 1_000, 1));
    pm.apply(&request(1), &at(0, 1_000, 1));
    pm.tick(&at(30, 31_000, 1));
    pm.checkpoint(&at(30, 31_000, 1));
    assert!(pm.store().load().unwrap().is_some());
    assert_eq!(
        content_dump(pm.store().connection(), &[RESTRICTION_TABLE]).unwrap(),
        history
    );
    pm.release(ExternalRelease::Admin, &at(31, 32_000, 1));
    let mut store = pm.into_store();
    // 18: kısıtlama bitince satır serbest durumla kalır (işaret korunur); açıkça
    // silinse de geçmiş kullanım süresi silinmez.
    assert_eq!(store.load_ledger(), free_ledger(1));
    assert_eq!(store.clear(), Ok(true));
    assert_eq!(store.clear(), Ok(false));
    assert_eq!(usage(store.connection()), before);
    assert_eq!(
        content_dump(store.connection(), &[RESTRICTION_TABLE]).unwrap(),
        history
    );
    assert!(integrity_ok(store.connection()).unwrap());
}
