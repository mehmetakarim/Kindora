//! P1.E.5A — kısıtlama durumunun agent çalışma zamanı (ADR-0016 §16).
//!
//! Gerçek SQLite dosyası ve agent'ın gerçek kullanım süresi deposuyla çalışır;
//! denetim dosyası kaynağı ve zaman **benzetimlidir**. Gerçek dosya güveni
//! (ACL, LocalService) Windows CI'da `ci/p1e5a-agent-restriction.ps1` ile
//! sınanır. Hiçbir test ekran üretmez veya girdiye müdahale etmez.

use agent_core::ScreenTimeService;
use restriction::{ReleaseReason, SnapshotState};
use restriction_control::security::SecurityRejection;
use restriction_control::{ControlError, ControlRequest, FileError};
use restriction_store::integrity::content_hash;
use restriction_store::{LedgerRead, RestrictionStore, RESTRICTION_TABLE};
use rusqlite::Connection;
use screen_time::engine::LifecycleEvent;
use screen_time::store::{Store, DB_FILE_NAME};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_agent::restriction::{
    ControlSource, DisabledReason, EpochSource, OsRandomEpoch, RestrictionConfig,
    RestrictionRuntime,
};

const WALL: u64 = 1_793_600_000_000;

/// Testin kendi geçici klasörü; düşerken silinir.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "kindora-e5a-rt-{}-{}-{name}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn db(&self) -> PathBuf {
        self.0.join(DB_FILE_NAME)
    }

    /// Agent deposunun oluşturduğu gerçek v1 veritabanı + biraz kullanım verisi.
    fn with_v1_usage(name: &str) -> TempDir {
        let t = TempDir::new(name);
        let mut store = Store::open(Some(&t.0), "p1d-run", WALL - 86_400_000);
        assert!(store.info().persistent);
        assert_eq!(store.info().schema_version, 1);
        let day = screen_time::calendar::LocalDate::parse("2026-11-01").unwrap();
        store
            .flush(
                &[screen_time::engine::Piece {
                    day,
                    state: ipc_protocol::UsageState::Active,
                    start_wall_ms: WALL - 86_400_000,
                    end_wall_ms: WALL - 86_400_000 + 1_234_000,
                    ms: 1_234_000,
                }],
                &[LifecycleEvent {
                    wall_ms: WALL - 86_400_000,
                    kind: "AGENT_START",
                    detail: "p1d".into(),
                }],
                &screen_time::breaks::BreakState::default(),
                None,
                WALL - 86_400_000,
            )
            .unwrap();
        drop(store);
        t
    }

    fn backups(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(&self.0)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().contains(".pre-v2-"))
            .collect();
        v.sort();
        v
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read_only(path: &Path) -> Connection {
    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap()
}

fn user_version(path: &Path) -> u32 {
    read_only(path)
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap()
}

fn v1_hash(path: &Path) -> String {
    content_hash(&read_only(path), &[RESTRICTION_TABLE]).unwrap()
}

/// Denetim dosyasının yerine geçen, sonucu testin belirlediği kaynak.
#[derive(Debug)]
struct Scripted {
    next: Mutex<Result<Option<ControlRequest>, FileError>>,
    loads: AtomicU32,
    seen_dirs: Mutex<Vec<PathBuf>>,
}

impl Scripted {
    fn new() -> Arc<Scripted> {
        Arc::new(Scripted {
            next: Mutex::new(Ok(None)),
            loads: AtomicU32::new(0),
            seen_dirs: Mutex::new(vec![]),
        })
    }

    fn set(&self, r: Result<Option<ControlRequest>, FileError>) {
        *self.next.lock().unwrap() = r;
    }

    fn apply(&self, id: u64, secs: u32) {
        self.set(Ok(Some(ControlRequest::Apply {
            request_id: id,
            duration_secs: secs,
        })));
    }

    fn release(&self, id: u64) {
        self.set(Ok(Some(ControlRequest::Release { request_id: id })));
    }

    fn loads(&self) -> u32 {
        self.loads.load(Ordering::SeqCst)
    }
}

impl ControlSource for Scripted {
    fn load(&self, dir: &Path) -> Result<Option<ControlRequest>, FileError> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        self.seen_dirs.lock().unwrap().push(dir.to_path_buf());
        self.next.lock().unwrap().clone()
    }
}

#[derive(Debug)]
struct CountingEpoch(AtomicU64);

impl EpochSource for CountingEpoch {
    fn generate(&self) -> Option<u64> {
        Some(self.0.fetch_add(1, Ordering::SeqCst))
    }
}

#[derive(Debug)]
struct FailingEpoch(Option<u64>);

impl EpochSource for FailingEpoch {
    fn generate(&self) -> Option<u64> {
        self.0
    }
}

/// Benzetimli agent: çalışma zamanını elle ilerletir.
struct Harness {
    rt: RestrictionRuntime,
    base: Instant,
    events: Vec<LifecycleEvent>,
}

impl Harness {
    fn start(cfg: RestrictionConfig, db: Option<&Path>, secs: u64) -> Harness {
        let (rt, events) =
            RestrictionRuntime::start(cfg, db, WALL + secs * 1000, 1_000 + secs * 1000);
        Harness {
            rt,
            base: Instant::now(),
            events,
        }
    }

    /// `secs` anındaki bir döngü adımı.
    fn tick(&mut self, secs: u64) -> Vec<LifecycleEvent> {
        let ev = self.rt.tick(
            self.base + Duration::from_secs(secs),
            WALL + secs * 1000,
            1_000 + secs * 1000,
            false,
        );
        self.events.extend(ev.iter().cloned());
        ev
    }

    /// `[from, to]` aralığında saniyede bir adım (agent döngüsü gibi).
    fn run(&mut self, from: u64, to: u64) {
        for s in from..=to {
            self.tick(s);
        }
    }

    fn count(&self, kind: &str) -> usize {
        self.events.iter().filter(|e| e.kind == kind).count()
    }

    fn details(&self, kind: &str) -> Vec<String> {
        self.events
            .iter()
            .filter(|e| e.kind == kind)
            .map(|e| e.detail.clone())
            .collect()
    }

    fn remaining_ms(&self, secs: u64) -> Option<u64> {
        match self
            .rt
            .snapshot(WALL + secs * 1000, 1_000 + secs * 1000)?
            .state
        {
            SnapshotState::Restricted { remaining_ms, .. } => Some(remaining_ms),
            SnapshotState::Free => None,
        }
    }
}

fn config(source: &Arc<Scripted>, epoch: u64, allow_migration: bool) -> RestrictionConfig {
    let mut cfg = RestrictionConfig::new(PathBuf::from("/kindora/install"), allow_migration);
    cfg.source = source.clone();
    cfg.epoch = Arc::new(CountingEpoch(AtomicU64::new(epoch)));
    cfg
}

/// Geçişi yapılmış veritabanında, etkin özellikle başlamış agent.
fn enabled(name: &str) -> (TempDir, Arc<Scripted>, Harness) {
    let t = TempDir::with_v1_usage(name);
    let source = Scripted::new();
    let h = Harness::start(config(&source, 1, true), Some(&t.db()), 0);
    assert_eq!(h.rt.disabled_reason(), None, "{:?}", h.events);
    (t, source, h)
}

fn ledger(path: &Path) -> (u64, String) {
    match RestrictionStore::from_connection(read_only(path)).load_ledger() {
        Ok(LedgerRead::Record(r)) => (r.last_request_id, r.state_json),
        other => panic!("kayıt bekleniyordu: {other:?}"),
    }
}

// ------------------------------------------------------ başlangıç ve geçiş

#[test]
fn agent_start_never_restricts_and_no_control_file_means_no_restriction() {
    let (t, source, mut h) = enabled("no-file");
    assert!(!h.rt.is_restricted());
    assert_eq!(h.count("RESTRICTION_ENABLED"), 1);
    h.run(0, 600);
    assert!(!h.rt.is_restricted());
    assert_eq!(h.count("RESTRICTION_APPLIED"), 0);
    assert_eq!(h.rt.last_request_id(), Some(0));
    // Yol her zaman agent'ın kendi klasörüdür; başka yol okunmaz.
    assert!(source
        .seen_dirs
        .lock()
        .unwrap()
        .iter()
        .all(|d| d == Path::new("/kindora/install")));
    assert_eq!(user_version(&t.db()), 2);
}

#[test]
fn polling_is_slow_and_bounded() {
    let (_t, source, mut h) = enabled("poll");
    h.run(0, 600);
    // 5 sn'de bir: 601 adımda en çok 121 okuma.
    assert!((115..=121).contains(&source.loads()), "{}", source.loads());

    // Hata durumunda da hızlanmaz ve aynı hata yeniden kaydedilmez.
    let before = source.loads();
    source.set(Err(FileError::Parse(ControlError::InvalidJson)));
    h.run(601, 1200);
    assert!(source.loads() - before <= 121);
    assert_eq!(h.count("RESTRICTION_DEV_REJECTED"), 1);
}

#[test]
fn migration_runs_only_when_explicitly_enabled() {
    let t = TempDir::with_v1_usage("no-migrate");
    let before = restriction_store::integrity::file_hash(&t.db()).unwrap();
    let source = Scripted::new();
    source.apply(1, 600);
    let mut h = Harness::start(config(&source, 1, false), Some(&t.db()), 0);
    assert_eq!(
        h.rt.disabled_reason(),
        Some(DisabledReason::MigrationNotEnabled)
    );
    assert_eq!(
        h.details("RESTRICTION_DISABLED"),
        ["reason=migration_not_enabled"]
    );
    h.run(0, 60);
    assert!(!h.rt.is_restricted());
    assert_eq!(source.loads(), 0, "kapalıyken denetim dosyası okunmaz");
    assert_eq!(user_version(&t.db()), 1);
    assert!(t.backups().is_empty());
    drop(h);
    assert_eq!(
        restriction_store::integrity::file_hash(&t.db()).unwrap(),
        before,
        "v1 dosyası değişmemeli"
    );
}

#[test]
fn migration_takes_a_verified_backup_and_keeps_v1_data() {
    let t = TempDir::with_v1_usage("migrate");
    let v1 = v1_hash(&t.db());
    let source = Scripted::new();
    let h = Harness::start(config(&source, 1, true), Some(&t.db()), 0);
    assert_eq!(h.rt.disabled_reason(), None);
    assert_eq!(h.count("DB_BACKUP_CREATED"), 1);
    assert_eq!(h.details("DB_MIGRATED"), ["from=1 to=2"]);
    assert_eq!(user_version(&t.db()), 2);
    assert_eq!(v1_hash(&t.db()), v1, "v1 tabloları aynen korunmalı");

    // Yedek: bağımsız, v1, içeriği geçiş öncesiyle aynı.
    let backups = t.backups();
    assert_eq!(backups.len(), 1);
    assert_eq!(user_version(&backups[0]), 1);
    assert_eq!(content_hash(&read_only(&backups[0]), &[]).unwrap(), v1);
    assert!(h.details("DB_BACKUP_CREATED")[0].contains(&format!("content_hash={v1}")));
    drop(h);

    // Kullanım süresi deposu v2 dosyayı kalıcı açar ve geçmişi görür.
    let store = Store::open(Some(&t.0), "after", WALL);
    assert!(store.info().persistent);
    assert_eq!(store.info().schema_version, 2);
    let day = screen_time::calendar::LocalDate::parse("2026-11-01").unwrap();
    assert_eq!(store.load_day(day).active_ms, 1_234_000);
    drop(store);

    // İkinci başlangıç: yeniden geçiş ve yeni yedek yok.
    let h = Harness::start(config(&source, 2, true), Some(&t.db()), 10);
    assert_eq!(h.count("DB_BACKUP_CREATED") + h.count("DB_MIGRATED"), 0);
    assert_eq!(t.backups().len(), 1);
}

#[test]
fn failed_backup_means_no_migration_and_no_restriction() {
    let t = TempDir::with_v1_usage("backup-fail");
    let before = v1_hash(&t.db());
    let source = Scripted::new();
    source.apply(1, 600);
    let mut cfg = config(&source, 1, true);
    cfg.backup_dir = Some(t.0.join("missing-dir"));
    let mut h = Harness::start(cfg, Some(&t.db()), 0);
    assert_eq!(h.rt.disabled_reason(), Some(DisabledReason::BackupFailed));
    assert_eq!(h.count("DB_BACKUP_FAILED"), 1);
    assert_eq!(h.count("DB_MIGRATED"), 0);
    h.run(0, 30);
    assert!(!h.rt.is_restricted());
    assert_eq!(user_version(&t.db()), 1, "yedek yoksa geçiş de yok");
    assert_eq!(v1_hash(&t.db()), before);
    assert!(t.backups().is_empty());
}

#[test]
fn unknown_or_broken_storage_keeps_the_feature_off() {
    let source = Scripted::new();
    source.apply(1, 600);

    // Kalıcı depo yok (bellek içi çalışma).
    let mut h = Harness::start(config(&source, 1, true), None, 0);
    assert_eq!(
        h.rt.disabled_reason(),
        Some(DisabledReason::NoPersistentStore)
    );
    h.run(0, 30);
    assert!(!h.rt.is_restricted());

    // Bilinmeyen daha yeni şema: dosyaya yazılmaz.
    let t = TempDir::with_v1_usage("v3");
    let conn = Connection::open(t.db()).unwrap();
    conn.execute_batch("PRAGMA user_version = 3;").unwrap();
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    conn.close().unwrap();
    let bytes = restriction_store::integrity::file_hash(&t.db()).unwrap();
    let mut h = Harness::start(config(&source, 1, true), Some(&t.db()), 0);
    assert_eq!(
        h.rt.disabled_reason(),
        Some(DisabledReason::UnsupportedSchema)
    );
    h.run(0, 30);
    drop(h);
    assert_eq!(
        restriction_store::integrity::file_hash(&t.db()).unwrap(),
        bytes
    );
    assert!(t.backups().is_empty());

    // Veritabanı dosyası SQLite değil.
    let t = TempDir::new("garbage");
    std::fs::write(t.db(), b"this is not a sqlite database at all").unwrap();
    let mut h = Harness::start(config(&source, 1, true), Some(&t.db()), 0);
    assert_eq!(
        h.rt.disabled_reason(),
        Some(DisabledReason::StoreOpenFailed)
    );
    h.run(0, 30);
    assert!(!h.rt.is_restricted());
    assert_eq!(
        std::fs::read(t.db()).unwrap(),
        b"this is not a sqlite database at all"
    );
}

#[test]
fn corrupt_restriction_record_is_handled_safely() {
    let (t, source, h) = enabled("corrupt-record");
    drop(h);
    let conn = Connection::open(t.db()).unwrap();
    conn.execute(
        "INSERT INTO restriction_state (id, state_version, state_json, updated_wall_ms)
         VALUES (1, 2, '{ half written', 0)
         ON CONFLICT(id) DO UPDATE SET state_json = excluded.state_json",
        [],
    )
    .unwrap();
    conn.close().unwrap();

    source.apply(5, 600);
    let mut h = Harness::start(config(&source, 2, true), Some(&t.db()), 10);
    assert_eq!(h.rt.disabled_reason(), None);
    assert_eq!(h.count("RESTRICTION_LEDGER_UNREADABLE"), 1);
    h.run(10, 120);
    assert!(!h.rt.is_restricted());
    assert_eq!(h.count("RESTRICTION_APPLIED"), 0);
    assert_eq!(
        h.count("RESTRICTION_REQUEST_REFUSED"),
        1,
        "bir kez kaydedilir"
    );
    // Kullanım verisi ve bozuk kayıt olduğu gibi durur.
    let raw: String = read_only(&t.db())
        .query_row("SELECT state_json FROM restriction_state", [], |r| r.get(0))
        .unwrap();
    assert_eq!(raw, "{ half written");
}

// ------------------------------------------------------------ çalışma dönemi

#[test]
fn every_agent_start_gets_a_unique_epoch_and_a_failed_epoch_disables_the_feature() {
    let t = TempDir::with_v1_usage("epoch");
    let source = Scripted::new();
    let mut seen = std::collections::HashSet::new();
    for i in 0..8 {
        let mut cfg = config(&source, 1, true);
        cfg.epoch = Arc::new(OsRandomEpoch);
        let mut h = Harness::start(cfg, Some(&t.db()), i);
        assert_eq!(h.rt.disabled_reason(), None);
        let epoch = h.rt.epoch().unwrap();
        assert_ne!(epoch.0, 0);
        assert_ne!(
            epoch.0,
            u64::from(std::process::id()),
            "PID kimlik değildir"
        );
        assert!(seen.insert(epoch.0), "dönem kimliği yinelendi");
        // Kimlik süreç ömrü boyunca sabittir.
        h.run(i, i + 20);
        assert_eq!(h.rt.epoch(), Some(epoch));
    }

    for failing in [None, Some(0)] {
        source.apply(900, 600);
        let mut cfg = config(&source, 1, true);
        cfg.epoch = Arc::new(FailingEpoch(failing));
        let mut h = Harness::start(cfg, Some(&t.db()), 100);
        assert_eq!(
            h.rt.disabled_reason(),
            Some(DisabledReason::EpochUnavailable)
        );
        h.run(100, 130);
        assert!(!h.rt.is_restricted());
        assert_eq!(h.count("RESTRICTION_APPLIED"), 0);
    }
}

#[test]
fn restarting_the_agent_releases_the_previous_restriction_and_does_not_reapply() {
    let (t, source, mut h) = enabled("restart");
    source.apply(42, 1800);
    h.run(0, 30);
    assert!(h.rt.is_restricted());
    let (last, state) = ledger(&t.db());
    assert_eq!(last, 42);
    assert!(state.contains("\"request_id\":42"));
    drop(h); // agent süreci bitti; kayıt etkin kaldı, dosya yerinde.

    let mut h = Harness::start(config(&source, 2, true), Some(&t.db()), 40);
    // Başlangıçta kısıtlama yok; neden epoch_changed.
    assert!(!h.rt.is_restricted());
    assert!(h.details("RESTRICTION_RELEASED")[0].starts_with("reason=epoch_changed"));
    h.run(40, 200);
    assert!(!h.rt.is_restricted());
    assert_eq!(h.count("RESTRICTION_APPLIED"), 0);
    assert_eq!(h.count("RESTRICTION_REQUEST_REPLAYED"), 1);
    assert_eq!(ledger(&t.db()).0, 42);
}

// ------------------------------------------------- uygulama, süre, yeniden oynatma

#[test]
fn valid_request_restricts_expires_and_is_never_replayed() {
    let (t, source, mut h) = enabled("apply");
    source.apply(42, 60);
    h.run(0, 4);
    assert!(h.rt.is_restricted());
    assert_eq!(h.count("RESTRICTION_APPLIED"), 1);
    assert!(h.details("RESTRICTION_APPLIED")[0].contains("request_id=42 secs=60"));
    assert_eq!(h.remaining_ms(4), Some(56_000));

    // Dosya yerinde: süre uzamaz.
    h.run(5, 59);
    assert_eq!(h.remaining_ms(59), Some(1_000));
    h.run(60, 60);
    assert!(!h.rt.is_restricted());
    assert!(h.details("RESTRICTION_RELEASED")[0].starts_with("reason=expired"));
    // Etkin kayıt temizlendi, işaret kaldı.
    assert_eq!(
        ledger(&t.db()),
        (42, r#"{"version":1,"restriction":null}"#.to_string())
    );

    // Dosya değişmeden kaldı: saatlerce yeniden okunsa da kısıtlama başlamaz.
    h.run(61, 4000);
    assert!(!h.rt.is_restricted());
    assert_eq!(h.count("RESTRICTION_APPLIED"), 1);
    assert_eq!(
        h.count("RESTRICTION_REQUEST_REPLAYED"),
        1,
        "bir kez kaydedilir"
    );

    // Dosya silindi ve aynı kimlikle yeniden oluşturuldu.
    source.set(Ok(None));
    h.run(4001, 4010);
    source.apply(42, 60);
    h.run(4011, 4100);
    assert!(!h.rt.is_restricted());
    assert_eq!(h.count("RESTRICTION_APPLIED"), 1);

    // Daha eski kimlik de reddedilir; yeni kimlik kabul edilir.
    source.apply(7, 1800);
    h.run(4101, 4200);
    assert!(!h.rt.is_restricted());
    source.apply(43, 30);
    h.run(4201, 4206);
    assert!(h.rt.is_restricted());
    assert_eq!(h.count("RESTRICTION_APPLIED"), 2);
    assert_eq!(h.rt.last_request_id(), Some(43));
}

#[test]
fn release_request_and_removed_file_end_the_restriction() {
    let (_t, source, mut h) = enabled("release");
    source.apply(1, 600);
    h.run(0, 10);
    assert!(h.rt.is_restricted());
    source.release(2);
    h.run(11, 16);
    assert!(!h.rt.is_restricted());
    assert!(h.details("RESTRICTION_RELEASED")[0].starts_with("reason=dev_release"));
    // Tekrarlanan release güvenlidir.
    h.run(17, 300);
    assert_eq!(h.count("RESTRICTION_RELEASED"), 1);
    assert_eq!(h.count("RESTRICTION_REQUEST_PROCESSED"), 2);

    // Dosyanın kaldırılması da serbest bırakır (ADR-0016 §4).
    source.apply(3, 600);
    h.run(301, 310);
    assert!(h.rt.is_restricted());
    source.set(Ok(None));
    h.run(311, 316);
    assert!(!h.rt.is_restricted());
    assert_eq!(h.count("RESTRICTION_CONTROL_REMOVED"), 1);
    // Aynı dosya geri konsa da yeniden başlamaz.
    source.apply(3, 600);
    h.run(317, 400);
    assert!(!h.rt.is_restricted());
}

#[test]
fn invalid_or_insecure_control_file_never_starts_and_ends_an_active_restriction() {
    let rejections = [
        (
            FileError::Parse(ControlError::InvalidJson),
            "code=parse_error:invalid_json",
        ),
        (
            FileError::Parse(ControlError::DurationAboveMaximum),
            "code=parse_error:duration_above_maximum",
        ),
        (
            FileError::FileInsecure(SecurityRejection::WritableBy {
                sid: "S-1-5-32-545".into(),
                mask: 0x2,
            }),
            "code=file_insecure:writable_by_untrusted",
        ),
        (
            FileError::DirInsecure(SecurityRejection::UntrustedOwner {
                sid: "S-1-5-21-1-2-3-1001".into(),
            }),
            "code=dir_insecure:untrusted_owner",
        ),
        (FileError::FileReparsePoint, "code=file_reparse_point"),
        (FileError::DirOpen { code: 5 }, "code=dir_open_failed"),
        (FileError::Unsupported, "code=unsupported_platform"),
    ];
    for (error, code) in rejections {
        // Kısıtlama yokken: başlatamaz.
        let (_t, source, mut h) = enabled("reject");
        source.set(Err(error.clone()));
        h.run(0, 120);
        assert!(!h.rt.is_restricted(), "{code}");
        assert_eq!(h.count("RESTRICTION_APPLIED"), 0, "{code}");
        assert_eq!(h.details("RESTRICTION_DEV_REJECTED"), [code]);
        // Kayıt yalnız kod taşır: yol, SID veya dosya içeriği yok.
        assert!(!h.details("RESTRICTION_DEV_REJECTED")[0].contains("S-1-"));

        // Kısıtlama sürerken: fail-open matrisi gereği kalkar.
        source.apply(10, 600);
        h.run(121, 130);
        assert!(h.rt.is_restricted(), "{code}");
        source.set(Err(error));
        h.run(131, 136);
        assert!(!h.rt.is_restricted(), "{code}");
        assert!(h
            .details("RESTRICTION_RELEASED")
            .last()
            .unwrap()
            .starts_with(&format!(
                "reason={}",
                ReleaseReason::InvalidRequest.as_str()
            )));
        // Dosya düzelse de aynı kimlik yeniden uygulanmaz.
        source.apply(10, 600);
        h.run(137, 200);
        assert!(!h.rt.is_restricted(), "{code}");
    }
}

#[test]
fn busy_control_file_is_retried_a_bounded_number_of_times() {
    let (_t, source, mut h) = enabled("busy");
    source.set(Err(FileError::FileBusy));
    h.run(0, 4);
    // İlk yoklama + 3 kısa deneme (1 sn arayla), sonra olağan aralık.
    assert_eq!(source.loads(), 4);
    assert_eq!(h.count("RESTRICTION_CONTROL_BUSY"), 1);
    h.run(5, 60);
    assert!(source.loads() <= 4 + 12, "{}", source.loads());
    assert!(!h.rt.is_restricted());

    // Yazar dosyayı kapatınca istek işlenir.
    source.apply(1, 600);
    h.run(61, 70);
    assert!(h.rt.is_restricted());

    // Meşgul dosya süren kısıtlamayı değiştirmez (geçici durum).
    source.set(Err(FileError::FileBusy));
    h.run(71, 120);
    assert!(h.rt.is_restricted());
    assert_eq!(h.count("RESTRICTION_RELEASED"), 0);
}

#[test]
fn clock_tampering_and_missing_time_evidence_fail_open() {
    let (_t, source, mut h) = enabled("clock");
    source.apply(1, 1800);
    h.run(0, 10);
    assert!(h.rt.is_restricted());
    // Duvar saati 10 dakika ileri alındı, monoton saat 1 sn ilerledi.
    let ev = h.rt.tick(
        h.base + Duration::from_secs(11),
        WALL + 611_000,
        1_000 + 11_000,
        false,
    );
    assert!(!h.rt.is_restricted());
    assert!(ev
        .iter()
        .any(|e| e.kind == "RESTRICTION_RELEASED" && e.detail.starts_with("reason=clock_")));

    // Uykudan dönüş bildirimi: süren kısıtlama kalkar ya da süresi düşülür;
    // hiçbir durumda uzamaz.
    source.apply(2, 60);
    h.run(700, 705);
    let restricted = h.rt.is_restricted();
    h.rt.tick(
        h.base + Duration::from_secs(706),
        WALL + 706_000,
        1_000 + 706_000,
        true,
    );
    if restricted && h.rt.is_restricted() {
        assert!(h.remaining_ms(706).unwrap() <= 60_000);
    }
}

// ------------------------------------------------ gerçek agent iş parçacığı

fn wait_until(what: &str, timeout: Duration, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < timeout, "zaman aşımı: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn count_events(dir: &Path, kind: &str) -> u64 {
    let conn = read_only(&dir.join(DB_FILE_NAME));
    conn.query_row(
        "SELECT COUNT(*) FROM lifecycle_events WHERE kind = ?1",
        [kind],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n as u64)
    .unwrap_or(0)
}

/// Agent iş parçacığını başlatır; düşerken durdurur (başarısız testte de).
struct RunningAgent {
    shutdown: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
    rt: Arc<windows_agent::screen_time::ScreenTimeRuntime>,
}

impl RunningAgent {
    fn start(dir: &Path, restriction: Option<RestrictionConfig>) -> RunningAgent {
        let mut cfg = windows_agent::screen_time::ScreenTimeConfig::new(Some(dir.into()), None);
        cfg.tick = Duration::from_millis(50);
        cfg.restriction = restriction;
        let shutdown = Arc::new(AtomicBool::new(false));
        let (rt, handle) = windows_agent::screen_time::start(cfg, shutdown.clone());
        let agent = RunningAgent {
            shutdown,
            handle: Some(handle),
            rt,
        };
        wait_until("agent durumu", Duration::from_secs(20), || {
            agent.rt.status().is_some()
        });
        agent
    }

    fn stop(mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            h.join().unwrap();
        }
    }
}

impl Drop for RunningAgent {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[test]
fn agent_without_the_flag_measures_usage_exactly_as_before() {
    let t = TempDir::new("agent-off");
    let agent = RunningAgent::start(&t.0, None);
    let status = agent.rt.status().unwrap();
    assert!(status.storage.persistent);
    assert_eq!(status.storage.schema_version, 1);
    std::thread::sleep(Duration::from_millis(400));
    agent.stop();

    // Şema v1, kısıtlama tablosu yok, yedek yok, kısıtlama olayı yok.
    assert_eq!(user_version(&t.db()), 1);
    let tables: i64 = read_only(&t.db())
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'restriction_state'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tables, 0);
    assert!(t.backups().is_empty());
    let restriction_events: i64 = read_only(&t.db())
        .query_row(
            "SELECT COUNT(*) FROM lifecycle_events WHERE kind LIKE 'RESTRICTION%' OR kind LIKE 'DB_M%' OR kind LIKE 'DB_B%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(restriction_events, 0);
    assert_eq!(count_events(&t.0, "AGENT_START"), 1);
    assert_eq!(count_events(&t.0, "AGENT_STOP"), 1);
}

#[test]
fn agent_thread_applies_expires_and_keeps_measuring() {
    let t = TempDir::new("agent-on");
    // Önce bayraksız çalışma: v1 veritabanı ve kullanım verisi oluşur.
    RunningAgent::start(&t.0, None).stop();
    assert_eq!(user_version(&t.db()), 1);

    let source = Scripted::new();
    let mut cfg = config(&source, 1, true);
    cfg.poll_every = Duration::from_millis(150);
    cfg.epoch = Arc::new(OsRandomEpoch);
    let agent = RunningAgent::start(&t.0, Some(cfg.clone()));
    wait_until("özellik etkin", Duration::from_secs(20), || {
        count_events(&t.0, "RESTRICTION_ENABLED") == 1
    });
    assert_eq!(count_events(&t.0, "DB_MIGRATED"), 1);
    assert_eq!(count_events(&t.0, "RESTRICTION_APPLIED"), 0);

    source.apply(42, 2);
    wait_until("kısıtlama uygulandı", Duration::from_secs(20), || {
        count_events(&t.0, "RESTRICTION_APPLIED") == 1
    });
    wait_until("süre doldu", Duration::from_secs(20), || {
        count_events(&t.0, "RESTRICTION_RELEASED") == 1
    });
    // Dosya yerinde: yeniden başlamaz.
    wait_until("tekrar oynatma kaydı", Duration::from_secs(20), || {
        count_events(&t.0, "RESTRICTION_REQUEST_REPLAYED") == 1
    });
    std::thread::sleep(Duration::from_millis(800));
    // Ölçüm sürüyor ve kalıcı.
    let status = agent.rt.status().unwrap();
    assert!(status.storage.persistent);
    assert!(
        agent.rt.health().iter().all(|c| c.ok),
        "{:?}",
        agent.rt.health()
    );
    agent.stop();
    assert_eq!(count_events(&t.0, "RESTRICTION_APPLIED"), 1);
    assert_eq!(ledger(&t.db()).0, 42);

    // Yeniden başlayan agent: aynı dosya, yeni dönem → kısıtlama yok.
    let agent = RunningAgent::start(&t.0, Some(cfg));
    wait_until("ikinci başlangıç", Duration::from_secs(20), || {
        count_events(&t.0, "RESTRICTION_ENABLED") == 2
    });
    std::thread::sleep(Duration::from_millis(800));
    agent.stop();
    assert_eq!(count_events(&t.0, "RESTRICTION_APPLIED"), 1);
    assert_eq!(count_events(&t.0, "AGENT_START"), 3);
    assert_eq!(count_events(&t.0, "AGENT_STOP"), 3);
    assert_eq!(t.backups().len(), 1);
}

// ------------------------------------------------ P1.E.5B: salt okunur durum

use agent_core::RestrictionQuery;
use ipc_protocol::{RestrictionState, RestrictionStatus};

fn ipc(h: &Harness, secs: u64) -> RestrictionStatus {
    let s = h.rt.ipc_status(WALL + secs * 1000, 1_000 + secs * 1000);
    assert_eq!(s.validate(), Ok(()), "{s:?}");
    assert_eq!(s.computed_at_ms, WALL + secs * 1000);
    // Yanıt yol, SID, dosya adı veya tam dönem kimliği taşımaz.
    let json = serde_json::to_string(&s).unwrap();
    for forbidden in ["kindora", "install", "S-1-", ".json", ".db", "\\\\", "/"] {
        assert!(!json.contains(forbidden), "{forbidden}: {json}");
    }
    s
}

#[test]
fn ipc_status_reflects_the_internal_state_from_one_time_sample() {
    assert_eq!(
        ipc_protocol::MAX_RESTRICTION_REMAINING_MS,
        u64::from(restriction::MAX_DURATION_SECS) * 1000
    );
    let t = TempDir::with_v1_usage("ipc-status");
    let source = Scripted::new();
    let mut h = Harness::start(
        config(&source, 0xAABB_CCDD_0000_0001, true),
        Some(&t.db()),
        0,
    );
    // Etkin, kısıtlama yok: FREE; önceki serbest bırakma yok.
    let s = ipc(&h, 0);
    assert_eq!(s.state, RestrictionState::Free);
    assert_eq!(s.active, None);
    assert_eq!(s.last_release_reason, None);
    assert_eq!(s.detail, None);
    // Dönem kimliğinin yalnız üst 32 biti.
    assert_eq!(s.agent_epoch.as_deref(), Some("aabbccdd"));

    source.apply(42, 60);
    h.run(0, 10);
    let s = ipc(&h, 10);
    assert_eq!(s.state, RestrictionState::Restricted);
    let a = s.active.clone().unwrap();
    assert_eq!(a.reason, "dev_file");
    assert_eq!(a.request_id, 42);
    assert_eq!(Some(a.remaining_ms), h.remaining_ms(10));
    assert_eq!(a.remaining_ms, 50_000);
    // Mutlak son tarih = uygulama anı + istenen süre (yoklama ilk adımda).
    assert_eq!(a.hard_deadline_ms, WALL + 60_000);
    assert_eq!(s.last_release_reason, None);
    // Kalan süre agent'ın durumundan gelir ve yalnız azalır.
    h.run(11, 30);
    assert_eq!(ipc(&h, 30).active.unwrap().remaining_ms, 30_000);

    // Süre doldu: FREE; neden "önceki" kısıtlamaya ait ayrı alanda.
    h.run(31, 70);
    let s = ipc(&h, 70);
    assert_eq!(s.state, RestrictionState::Free);
    assert_eq!(s.active, None);
    assert_eq!(s.last_release_reason.as_deref(), Some("expired"));

    // Yeni kısıtlama: etkin neden `dev_file`; `expired` öncekinin bitiş nedeni
    // olarak ayrı kalır ve etkin kısıtlamanın nedeni gibi görünmez.
    source.apply(43, 600);
    h.run(71, 80);
    let s = ipc(&h, 80);
    assert_eq!(s.state, RestrictionState::Restricted);
    assert_eq!(s.active.as_ref().unwrap().reason, "dev_file");
    assert_eq!(s.active.as_ref().unwrap().request_id, 43);
    assert_eq!(s.last_release_reason.as_deref(), Some("expired"));
    drop(h);

    // Agent yeniden başladı: yeni dönem etiketi, başlangıçta kısıtlama yok;
    // önceki dönemin kısıtlaması RESTRICTED olarak görünmez.
    let h = Harness::start(
        config(&source, 0x1122_3344_0000_0002, true),
        Some(&t.db()),
        90,
    );
    let s = ipc(&h, 90);
    assert_eq!(s.state, RestrictionState::Free);
    assert_eq!(s.active, None);
    assert_eq!(s.last_release_reason.as_deref(), Some("epoch_changed"));
    assert_eq!(s.agent_epoch.as_deref(), Some("11223344"));
}

#[test]
fn ipc_status_distinguishes_disabled_reasons() {
    // v1 veritabanı, geçiş izni yok.
    let t = TempDir::with_v1_usage("ipc-disabled");
    let source = Scripted::new();
    let h = Harness::start(config(&source, 7 << 32, false), Some(&t.db()), 0);
    let s = ipc(&h, 0);
    assert_eq!(s.state, RestrictionState::Disabled);
    assert_eq!(s.detail.as_deref(), Some("migration_not_enabled"));
    assert_eq!(s.active, None);
    // Kalıcı depo yok.
    let h = Harness::start(config(&source, 7 << 32, true), None, 0);
    assert_eq!(ipc(&h, 0).detail.as_deref(), Some("no_persistent_store"));
    // Dönem kimliği üretilemedi.
    let mut cfg = config(&source, 1, true);
    cfg.epoch = Arc::new(FailingEpoch(None));
    let h = Harness::start(cfg, Some(&t.db()), 0);
    let s = ipc(&h, 0);
    assert_eq!(s.state, RestrictionState::Disabled);
    assert_eq!(s.detail.as_deref(), Some("epoch_unavailable"));
    assert_eq!(s.agent_epoch, None);
}

fn query(agent: &RunningAgent) -> Option<RestrictionStatus> {
    let s = agent.rt.restriction_status();
    if let Some(s) = &s {
        assert_eq!(s.validate(), Ok(()), "{s:?}");
    }
    s
}

fn wait_state(agent: &RunningAgent, what: &str, want: RestrictionState) -> RestrictionStatus {
    let mut last = None;
    wait_until(what, Duration::from_secs(20), || {
        last = query(agent);
        last.as_ref().is_some_and(|s| s.state == want)
    });
    last.unwrap()
}

#[test]
fn agent_thread_publishes_disabled_free_restricted_and_free_again() {
    let t = TempDir::new("ipc-thread");
    // Bayraksız agent: DISABLED (UNAVAILABLE veya FREE değil).
    let agent = RunningAgent::start(&t.0, None);
    let s = wait_state(&agent, "bayraksız durum", RestrictionState::Disabled);
    assert_eq!(s.detail.as_deref(), Some("not_enabled"));
    assert_eq!(s.agent_epoch, None);
    agent.stop();

    let source = Scripted::new();
    let mut cfg = config(&source, 1, true);
    cfg.poll_every = Duration::from_millis(150);
    cfg.epoch = Arc::new(OsRandomEpoch);
    let agent = RunningAgent::start(&t.0, Some(cfg.clone()));
    let free = wait_state(&agent, "etkin ve serbest", RestrictionState::Free);
    assert_eq!(free.last_release_reason, None);
    let first_epoch = free.agent_epoch.clone().expect("dönem etiketi");

    source.apply(42, 3);
    let r = wait_state(&agent, "kısıtlı", RestrictionState::Restricted);
    let a = r.active.clone().unwrap();
    assert_eq!((a.reason.as_str(), a.request_id), ("dev_file", 42));
    assert!(a.remaining_ms > 0 && a.remaining_ms <= 3_000, "{a:?}");
    assert!(a.hard_deadline_ms >= r.computed_at_ms);
    // Kalan süre agent'ın saatinde azalır.
    std::thread::sleep(Duration::from_millis(600));
    if let Some(later) = query(&agent).and_then(|s| s.active) {
        assert!(later.remaining_ms < a.remaining_ms, "{later:?} / {a:?}");
    }
    let s = wait_state(&agent, "süre doldu", RestrictionState::Free);
    // OBS-015: süre tam vaktinde biterken monoton saat 1 ms gerideyse etiket
    // `hard_deadline` olur (zamanlama doğrudur; yalnız tanılama etiketi farklı).
    // Kısıtlama 3 sn'lik isteğin sonunda kalktığı için ikisi de normal bitiştir.
    assert!(
        matches!(
            s.last_release_reason.as_deref(),
            Some("expired" | "hard_deadline")
        ),
        "{:?}",
        s.last_release_reason
    );
    assert_eq!(s.agent_epoch.as_deref(), Some(first_epoch.as_str()));

    source.apply(43, 600);
    wait_state(&agent, "ikinci kısıtlama", RestrictionState::Restricted);
    agent.stop();

    // Yeniden başlatma: yeni dönem, FREE; önceki kısıtlama görünmez.
    let agent = RunningAgent::start(&t.0, Some(cfg));
    let s = wait_state(&agent, "yeniden başlatma", RestrictionState::Free);
    assert_eq!(s.last_release_reason.as_deref(), Some("epoch_changed"));
    assert_ne!(s.agent_epoch.as_deref(), Some(first_epoch.as_str()));
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(query(&agent).unwrap().state, RestrictionState::Free);
    agent.stop();
    assert_eq!(count_events(&t.0, "RESTRICTION_APPLIED"), 2);
}

fn start_raw(
    cfg: windows_agent::screen_time::ScreenTimeConfig,
) -> (
    Arc<windows_agent::screen_time::ScreenTimeRuntime>,
    RunningAgentGuard,
) {
    let shutdown = Arc::new(AtomicBool::new(false));
    let (rt, handle) = windows_agent::screen_time::start(cfg, shutdown.clone());
    (rt, RunningAgentGuard(shutdown, Some(handle)))
}

/// Düşerken agent iş parçacığını durdurur.
struct RunningAgentGuard(Arc<AtomicBool>, Option<std::thread::JoinHandle<()>>);

impl Drop for RunningAgentGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
        if let Some(h) = self.1.take() {
            let _ = h.join();
        }
    }
}

#[test]
fn nothing_is_published_before_the_engine_starts_and_stale_snapshots_are_not_served() {
    // 1) Motor başlamadan (başlangıç kapısı): durum yok → UNAVAILABLE.
    let t = TempDir::new("ipc-gate");
    let gate = t.0.join("engine.gate");
    let mut cfg = windows_agent::screen_time::ScreenTimeConfig::new(Some(t.0.clone()), None);
    cfg.tick = Duration::from_millis(50);
    cfg.start_gate = Some(gate.clone());
    let (rt, _guard) = start_raw(cfg);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(rt.restriction_status(), None);
    // Agent çekirdeği bunu hata kodu yerine UNAVAILABLE durumu olarak yanıtlar.
    let state = agent_core::AgentState::new(ipc_protocol::RunMode::Console)
        .with_screen_time(rt.clone())
        .with_restriction(rt.clone());
    let mut handler =
        agent_core::handler::SessionHandler::new(agent_core::ConnectionLimits::default());
    let ask = |h: &mut agent_core::handler::SessionHandler, id: &str| {
        let body = serde_json::to_vec(&ipc_protocol::Request::new(
            id,
            ipc_protocol::CommandType::GetRestriction,
        ))
        .unwrap();
        match h.handle(&state, &body).0.payload {
            Some(ipc_protocol::Payload::Restriction(s)) => s,
            other => panic!("unexpected {other:?}"),
        }
    };
    let s = ask(&mut handler, "g-1");
    assert_eq!(s.state, RestrictionState::Unavailable);
    assert_eq!(s.detail.as_deref(), Some("engine_not_ready"));
    std::fs::write(&gate, b"go").unwrap();
    wait_until("motor başladı", Duration::from_secs(20), || {
        rt.restriction_status().is_some()
    });
    // Aynı bağlantıda (aynı işleyici) artık gerçek durum; hata sayacı 0.
    let s = ask(&mut handler, "g-2");
    assert_eq!(s.state, RestrictionState::Disabled);
    assert_eq!(handler.errors(), 0);
    drop(_guard);

    // 2) Bayat anlık görüntü: motor döngüsü seyrek (5 sn), tazelik 100 ms.
    //    Yayımdan 100 ms sonra eski durum güncel gibi sunulmaz.
    let t = TempDir::new("ipc-stale");
    RunningAgent::start(&t.0, None).stop();
    let source = Scripted::new();
    source.apply(42, 600);
    let mut rc = config(&source, 1, true);
    rc.poll_every = Duration::from_millis(50);
    let mut cfg = windows_agent::screen_time::ScreenTimeConfig::new(Some(t.0.clone()), None);
    cfg.tick = Duration::from_secs(5);
    cfg.restriction = Some(rc);
    cfg.restriction_fresh_for = Duration::from_millis(100);
    let (rt, _guard) = start_raw(cfg);
    // İlk adımda kısıtlama uygulanır ve RESTRICTED yayımlanır...
    let mut saw_restricted = false;
    wait_until("ilk yayım", Duration::from_secs(20), || {
        match rt.restriction_status() {
            Some(s) if s.state == RestrictionState::Restricted => {
                saw_restricted = true;
                true
            }
            Some(s) => s.detail.as_deref() == Some("stale_snapshot"),
            None => false,
        }
    });
    // ...ama tazeliği bitince, sonraki adıma kadar RESTRICTED sunulmaz.
    std::thread::sleep(Duration::from_millis(300));
    let s = rt.restriction_status().unwrap();
    assert_eq!(s.state, RestrictionState::Unavailable, "{s:?}");
    assert_eq!(s.detail.as_deref(), Some("stale_snapshot"));
    assert_eq!(s.active, None);
    let _ = saw_restricted;
}
