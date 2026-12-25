//! Politika isteği → depo senaryoları (P2.A, ADR-0018): geçersiz politika,
//! eşzamanlı düzenleme, tekrar, kayıt tutarlılığı, yazma başarısızlığı.

use ipc_protocol::{PolicyChangeOutcome, PolicyRules, MAX_POLICY_HISTORY};
use policy_admin::request::{encode_request, parse_request, MAX_REQUEST_FILE_BYTES};
use policy_admin::store::{MAX_CHANGE_ROWS, POLICY_DB_FILE_NAME, POLICY_STORE_SCHEMA_VERSION};
use policy_admin::{
    Decision, Manager, PolicyRequest, PolicyStore, RequestError, StoreError,
    AUTHORITY_DEV_ADMIN_FILE,
};
use screen_time::policy::{Policy, BUILTIN_DEFAULT};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

static SEQ: AtomicU32 = AtomicU32::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "kd-pa-{}-{}-{tag}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&d);
    d
}

/// Örnek ebeveyn kuralları: hafta içi 2 sa, hafta sonu 3 sa; 45 dk'da 10 dk
/// mola; hafta içi 16:00–20:00, hafta sonu 10:00–21:00.
fn rules() -> PolicyRules {
    serde_json::from_str(
        r#"{"daily_limit_secs":7200,"weekday_limit_secs":7200,"weekend_limit_secs":10800,
            "allowed_hours":{"weekday":[["16:00","20:00"]],"weekend":[["10:00","21:00"]]},
            "break_interval_secs":2700,"break_duration_secs":600,
            "first_warning_secs":300,"final_warning_secs":60,"idle_threshold_secs":300}"#,
    )
    .unwrap()
}

fn req(id: u64, base: u32, rules: PolicyRules) -> PolicyRequest {
    PolicyRequest {
        request_id: id,
        base_revision: base,
        rules,
    }
}

fn ids() -> impl FnMut() -> Option<String> {
    let mut n = 0u32;
    move || {
        n += 1;
        Some(format!("policy-{n:04}"))
    }
}

fn manager() -> Manager {
    Manager::new(PolicyStore::in_memory(), AUTHORITY_DEV_ADMIN_FILE)
}

fn applied(d: Decision) -> (policy_admin::Managed, ipc_protocol::PolicyChange) {
    match d {
        Decision::Applied(m, c) => (*m, c),
        other => panic!("expected Applied, got {other:?}"),
    }
}

fn rejected(d: Decision) -> ipc_protocol::PolicyChange {
    match d {
        Decision::Rejected(c) => c,
        other => panic!("expected Rejected, got {other:?}"),
    }
}

#[test]
fn the_first_save_creates_the_policy_and_later_saves_keep_its_identity() {
    let mut m = manager();
    assert_eq!(m.current(), Ok(None));
    let mut id = ids();
    let (first, change) = applied(m.handle(&req(10, 0, rules()), 1_000, &mut id));
    assert_eq!(first.meta.policy_id, "policy-0001");
    assert_eq!((first.meta.revision, first.policy.version), (1, 1));
    assert_eq!(first.meta.updated_at_ms, 1_000);
    assert_eq!(first.meta.updated_by, AUTHORITY_DEV_ADMIN_FILE);
    assert_eq!(
        (first.meta.device_id.clone(), first.meta.child_id.clone()),
        (None, None)
    );
    assert_eq!(change.outcome, PolicyChangeOutcome::Applied);
    assert_eq!((change.from_revision, change.to_revision), (0, 1));
    assert_eq!(first.policy.break_interval_secs, 2700);
    assert_eq!(first.policy.schedule.days[0].limit_secs, Some(7200));
    assert_eq!(first.policy.schedule.days[6].limit_secs, Some(10_800));
    assert_eq!(m.current().unwrap().as_ref(), Some(&first));

    // Sonraki değişiklik: aynı politika kimliği, sürüm + 1.
    let mut changed = rules();
    changed.weekend_limit_secs = Some(14_400);
    let (second, change) = applied(m.handle(&req(11, 1, changed), 2_000, &mut id));
    assert_eq!(second.meta.policy_id, "policy-0001");
    assert_eq!(second.meta.revision, 2);
    assert_eq!((change.from_revision, change.to_revision), (1, 2));
    assert_eq!(second.policy.schedule.days[5].limit_secs, Some(14_400));
    assert_eq!(m.store().last_request_id(), 11);
    assert_eq!(m.store().change_count(), 2);
}

#[test]
fn an_invalid_policy_is_rejected_and_the_previous_one_stays() {
    let mut m = manager();
    let mut id = ids();
    let (first, _) = applied(m.handle(&req(1, 0, rules()), 1_000, &mut id));

    type Break = Box<dyn Fn(&mut PolicyRules)>;
    let cases: Vec<(&str, Break)> = vec![
        (
            "daily_limit_secs_out_of_range",
            Box::new(|r| r.daily_limit_secs = 30),
        ),
        (
            "schedule_limit_secs_out_of_range",
            Box::new(|r| r.weekend_limit_secs = Some(90_000)),
        ),
        (
            "break_interval_secs_out_of_range",
            Box::new(|r| r.break_interval_secs = 20_000),
        ),
        (
            "break_duration_secs_out_of_range",
            Box::new(|r| r.break_duration_secs = 5),
        ),
        ("warning_order", Box::new(|r| r.first_warning_secs = 60)),
        (
            "bad_time",
            Box::new(|r| {
                r.allowed_hours.as_mut().unwrap().weekday = Some(vec![["4pm".into(), "8pm".into()]])
            }),
        ),
        (
            "bad_window",
            Box::new(|r| {
                r.allowed_hours.as_mut().unwrap().weekday =
                    Some(vec![["20:00".into(), "16:00".into()]])
            }),
        ),
        (
            "windows_overlap",
            Box::new(|r| {
                r.allowed_hours.as_mut().unwrap().weekend = Some(vec![
                    ["10:00".into(), "14:00".into()],
                    ["13:00".into(), "21:00".into()],
                ])
            }),
        ),
        (
            "unknown_day",
            Box::new(|r| r.schedule = Some([("funday".to_owned(), Default::default())].into())),
        ),
    ];
    let mut request_id = 1;
    for (code, break_it) in cases {
        request_id += 1;
        let mut bad = rules();
        break_it(&mut bad);
        let change = rejected(m.handle(&req(request_id, 1, bad), 5_000, &mut id));
        assert_eq!(
            change.outcome,
            PolicyChangeOutcome::RejectedInvalid,
            "{code}"
        );
        assert_eq!(change.code.as_deref(), Some(code));
        assert_eq!((change.from_revision, change.to_revision), (1, 1));
        assert_eq!(m.current().unwrap().as_ref(), Some(&first), "{code}");
    }
    // Her ret denetim kaydındadır; reddedilen istek yeniden işlenmez.
    assert_eq!(m.store().change_count(), 10);
    assert_eq!(m.store().last_request_id(), request_id);
    assert_eq!(
        m.handle(&req(request_id, 1, rules()), 6_000, &mut id),
        Decision::AlreadyHandled
    );
    // Geçerli bir istek hâlâ aynı sürümden devam eder.
    let (next, _) = applied(m.handle(&req(request_id + 1, 1, rules()), 7_000, &mut id));
    assert_eq!(next.meta.revision, 2);
}

#[test]
fn concurrent_edits_are_detected_by_the_base_revision() {
    let mut m = manager();
    let mut id = ids();
    applied(m.handle(&req(1, 0, rules()), 1_000, &mut id));
    // İki panel sürüm 1'i açtı; ilki kaydetti.
    let mut a = rules();
    a.weekday_limit_secs = Some(3600);
    let (after_a, _) = applied(m.handle(&req(2, 1, a), 2_000, &mut id));
    // İkincisi hâlâ sürüm 1'e göre kaydetmeye çalışıyor: reddedilir.
    let mut b = rules();
    b.weekday_limit_secs = Some(5400);
    let change = rejected(m.handle(&req(3, 1, b.clone()), 3_000, &mut id));
    assert_eq!(change.outcome, PolicyChangeOutcome::RejectedConflict);
    assert_eq!(change.code.as_deref(), Some("base_revision_mismatch"));
    assert_eq!((change.from_revision, change.to_revision), (2, 2));
    assert_eq!(m.current().unwrap().as_ref(), Some(&after_a));
    // Güncel sürümü yükleyip yeniden kaydeden panel başarılı olur.
    let (after_b, _) = applied(m.handle(&req(4, 2, b), 4_000, &mut id));
    assert_eq!(after_b.meta.revision, 3);
    assert_eq!(after_b.policy.schedule.days[0].limit_secs, Some(5400));
    // Gelecekteki bir sürüme dayanan ya da ilk kayıtta sürüm bekleyen istek de reddedilir.
    assert_eq!(
        rejected(m.handle(&req(5, 9, rules()), 5_000, &mut id)).outcome,
        PolicyChangeOutcome::RejectedConflict
    );
    let mut fresh = manager();
    assert_eq!(
        rejected(fresh.handle(&req(1, 1, rules()), 1_000, &mut id)).outcome,
        PolicyChangeOutcome::RejectedConflict
    );
    assert_eq!(fresh.current(), Ok(None));
}

#[test]
fn old_and_repeated_requests_are_ignored_without_new_records() {
    let mut m = manager();
    let mut id = ids();
    applied(m.handle(&req(100, 0, rules()), 1_000, &mut id));
    for stale in [100, 99, 1] {
        assert_eq!(
            m.handle(&req(stale, 1, rules()), 2_000, &mut id),
            Decision::AlreadyHandled
        );
    }
    assert_eq!(m.store().change_count(), 1);
    assert_eq!(m.current().unwrap().unwrap().meta.revision, 1);
}

#[test]
fn a_failed_write_changes_nothing_and_the_request_can_be_retried() {
    let mut m = manager();
    let mut id = ids();
    let (first, _) = applied(m.handle(&req(1, 0, rules()), 1_000, &mut id));
    let mut changed = rules();
    changed.daily_limit_secs = 3600;

    m.store().break_writes_for_tests();
    let change = rejected(m.handle(&req(2, 1, changed.clone()), 2_000, &mut id));
    assert_eq!(change.outcome, PolicyChangeOutcome::FailedStore);
    assert_eq!(change.code.as_deref(), Some("policy_store_write_failed"));
    assert_eq!((change.from_revision, change.to_revision), (1, 1));
    // Ne politika ne sürüm ne de son istek kimliği değişti; yarım kayıt yok.
    assert_eq!(m.current().unwrap().as_ref(), Some(&first));
    assert_eq!(m.store().last_request_id(), 1);
    assert_eq!(m.store().change_count(), 1);
    // Geçersiz istek de kaydedilemez ama yine reddedilir.
    let mut bad = rules();
    bad.daily_limit_secs = 1;
    assert_eq!(
        rejected(m.handle(&req(3, 1, bad), 2_500, &mut id)).outcome,
        PolicyChangeOutcome::RejectedInvalid
    );
    assert_eq!(m.current().unwrap().as_ref(), Some(&first));

    // Depo düzelince aynı istek uygulanır.
    m.store().repair_writes_for_tests();
    let (second, _) = applied(m.handle(&req(2, 1, changed), 3_000, &mut id));
    assert_eq!(second.meta.revision, 2);
    assert_eq!(second.policy.daily_limit_secs, 3600);

    // Politika kimliği üretilemezse ilk kayıt yapılmaz.
    let mut fresh = manager();
    let change = rejected(fresh.handle(&req(1, 0, rules()), 1_000, &mut || None));
    assert_eq!(change.code.as_deref(), Some("policy_id_unavailable"));
    assert_eq!(fresh.current(), Ok(None));
    assert_eq!(fresh.store().last_request_id(), 0);
}

#[test]
fn the_policy_and_its_history_survive_a_restart_in_their_own_file() {
    let dir = temp_dir("persist");
    // Kullanım veritabanı yerinde ve dokunulmamış kalmalı.
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("kindora.db"), b"usage database stand-in").unwrap();
    let mut id = ids();
    {
        let mut m = Manager::new(PolicyStore::open(&dir).unwrap(), AUTHORITY_DEV_ADMIN_FILE);
        applied(m.handle(&req(1, 0, rules()), 1_000, &mut id));
        let mut bad = rules();
        bad.daily_limit_secs = 1;
        rejected(m.handle(&req(2, 1, bad), 2_000, &mut id));
        let mut changed = rules();
        changed.break_duration_secs = 900;
        applied(m.handle(&req(3, 1, changed), 3_000, &mut id));
    }
    let m = Manager::new(PolicyStore::open(&dir).unwrap(), AUTHORITY_DEV_ADMIN_FILE);
    let current = m.current().unwrap().unwrap();
    assert_eq!(current.meta.revision, 2);
    assert_eq!(current.meta.policy_id, "policy-0001");
    assert_eq!(current.policy.break_duration_secs, 900);
    assert_eq!(m.store().last_request_id(), 3);
    let history = m.store().history(MAX_POLICY_HISTORY);
    assert_eq!(
        history
            .iter()
            .map(|c| (c.request_id, c.outcome))
            .collect::<Vec<_>>(),
        vec![
            (3, PolicyChangeOutcome::Applied),
            (2, PolicyChangeOutcome::RejectedInvalid),
            (1, PolicyChangeOutcome::Applied),
        ]
    );
    assert!(history
        .iter()
        .all(|c| c.authority == AUTHORITY_DEV_ADMIN_FILE));
    drop(m);

    assert_eq!(
        std::fs::read(dir.join("kindora.db")).unwrap(),
        b"usage database stand-in"
    );
    let conn = rusqlite::Connection::open(dir.join(POLICY_DB_FILE_NAME)).unwrap();
    let v: u32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, POLICY_STORE_SCHEMA_VERSION);
    // Uygulanan kayıtlar kuralları taşır; reddedilenler taşımaz.
    let with_rules: i64 = conn
        .query_row(
            "SELECT count(*) FROM policy_changes WHERE rules_json IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(with_rules, 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_damaged_or_newer_store_is_refused_and_never_overwritten() {
    let dir = temp_dir("damaged");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(POLICY_DB_FILE_NAME),
        b"this is not sqlite at all......",
    )
    .unwrap();
    assert!(matches!(
        PolicyStore::open(&dir),
        Err(StoreError::Corrupt(_))
    ));
    assert_eq!(
        std::fs::read(dir.join(POLICY_DB_FILE_NAME)).unwrap(),
        b"this is not sqlite at all......",
        "bozuk depo silinmez"
    );
    let _ = std::fs::remove_dir_all(&dir);

    let dir = temp_dir("newer");
    drop(PolicyStore::open(&dir).unwrap());
    {
        let conn = rusqlite::Connection::open(dir.join(POLICY_DB_FILE_NAME)).unwrap();
        conn.execute_batch("PRAGMA user_version = 7;").unwrap();
    }
    assert_eq!(
        PolicyStore::open(&dir).unwrap_err(),
        StoreError::NewerSchema(7)
    );
    let _ = std::fs::remove_dir_all(&dir);

    // Elle bozulmuş güncel kayıt: okunmaz ve üstüne yazılmaz.
    let dir = temp_dir("tampered");
    let mut id = ids();
    {
        let mut m = Manager::new(PolicyStore::open(&dir).unwrap(), AUTHORITY_DEV_ADMIN_FILE);
        applied(m.handle(&req(1, 0, rules()), 1_000, &mut id));
    }
    {
        let conn = rusqlite::Connection::open(dir.join(POLICY_DB_FILE_NAME)).unwrap();
        conn.execute(
            "UPDATE managed_policy SET rules_json = replace(rules_json, '\"daily_limit_secs\":7200', '\"daily_limit_secs\":5')",
            [],
        )
        .unwrap();
    }
    let mut m = Manager::new(PolicyStore::open(&dir).unwrap(), AUTHORITY_DEV_ADMIN_FILE);
    assert!(matches!(m.current(), Err(StoreError::Corrupt(_))));
    let change = rejected(m.handle(&req(2, 1, rules()), 2_000, &mut id));
    assert_eq!(change.outcome, PolicyChangeOutcome::FailedStore);
    assert_eq!(change.code.as_deref(), Some("policy_store_corrupt"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn untrusted_or_unreadable_files_are_recorded_and_the_log_is_bounded() {
    let mut m = manager();
    let mut id = ids();
    applied(m.handle(&req(1, 0, rules()), 1_000, &mut id));
    let c = m.record_unusable(
        PolicyChangeOutcome::RejectedUntrusted,
        "file_insecure",
        2_000,
    );
    assert_eq!((c.request_id, c.from_revision, c.to_revision), (0, 1, 1));
    assert_eq!(c.code.as_deref(), Some("file_insecure"));
    // Kimliksiz kayıt tekrar korumasını ilerletmez.
    assert_eq!(m.store().last_request_id(), 1);
    assert_eq!(m.current().unwrap().unwrap().meta.revision, 1);

    for i in 0..(MAX_CHANGE_ROWS as u64 + 50) {
        m.record_unusable(
            PolicyChangeOutcome::RejectedInvalid,
            "request_parse_error",
            3_000 + i,
        );
    }
    assert_eq!(m.store().change_count(), MAX_CHANGE_ROWS as u64);
    assert_eq!(
        m.store().history(MAX_POLICY_HISTORY).len(),
        MAX_POLICY_HISTORY
    );
    assert_eq!(m.current().unwrap().unwrap().meta.revision, 1);
}

#[test]
fn request_files_are_parsed_strictly() {
    let text = encode_request(42, 3, &rules());
    assert!(text.len() < MAX_REQUEST_FILE_BYTES, "{}", text.len());
    let r = parse_request(text.as_bytes()).unwrap();
    assert_eq!((r.request_id, r.base_revision), (42, 3));
    assert_eq!(r.rules, rules());
    let mut bom = b"\xEF\xBB\xBF".to_vec();
    bom.extend(text.as_bytes());
    assert!(parse_request(&bom).is_ok());

    // En büyük çizelge de sınırın içinde.
    let day = r#"{"limit_secs":86400,"allowed_hours":[["00:00","05:59"],["06:00","11:59"],["12:00","17:59"],["18:00","24:00"]]}"#;
    let all: Vec<String> = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
        .iter()
        .map(|n| format!("\"{n}\":{day}"))
        .collect();
    let mut big = rules();
    big.schedule = serde_json::from_str(&format!("{{{}}}", all.join(","))).unwrap();
    let text_big = encode_request(u64::MAX >> 11, 1_000_000, &big);
    assert!(
        text_big.len() < MAX_REQUEST_FILE_BYTES,
        "{}",
        text_big.len()
    );
    assert!(parse_request(text_big.as_bytes()).is_ok());
    assert!(Policy::from_rules(1, &big).is_ok());

    let bad: Vec<(String, &str)> = vec![
        ("{".into(), "request_parse_error"),
        (
            text.replace("kindora-parent-policy-request", "kindora-dev-policy"),
            "request_wrong_kind",
        ),
        (
            text.replace("\"format_version\":1", "\"format_version\":2"),
            "request_unsupported_format",
        ),
        (
            text.replace("\"request_id\":42", "\"request_id\":0"),
            "request_bad_id",
        ),
        (
            text.replace("\"request_id\":42", "\"request_id\":9007199254740992"),
            "request_bad_id",
        ),
        (
            text.replace("\"request_id\":42", "\"request_id\":-1"),
            "request_parse_error",
        ),
        (
            text.replace("\"base_revision\":3", "\"base_revision\":\"3\""),
            "request_parse_error",
        ),
        (
            text.replace("\"kind\"", "\"authority\":\"parent\",\"kind\""),
            "request_parse_error",
        ),
        (
            text.replace(
                "\"daily_limit_secs\"",
                "\"lock_now\":true,\"daily_limit_secs\"",
            ),
            "request_parse_error",
        ),
        (
            format!("{text}{}", " ".repeat(MAX_REQUEST_FILE_BYTES)),
            "request_too_large",
        ),
    ];
    for (body, code) in bad {
        let e = parse_request(body.as_bytes()).unwrap_err();
        assert_eq!(e.code(), code, "{body:.80}");
        assert!(!matches!(e, RequestError::Parse(ref m) if m.is_empty()));
    }
    // Ayrıştırma kuralları doğrulamaz; doğrulama yöneticide yapılır.
    let odd = text.replace("\"daily_limit_secs\":7200", "\"daily_limit_secs\":1");
    assert!(parse_request(odd.as_bytes()).is_ok());
    assert_eq!(BUILTIN_DEFAULT.daily_limit_secs, 7200);
}
