//! P2.A — yerel ebeveyn politika yönetiminin agent çalışma zamanı (ADR-0018).
//!
//! Gerçek agent iş parçacığı, gerçek kullanım veritabanı ve gerçek politika
//! deposuyla çalışır; istek dosyası kaynağı **benzetimlidir**. Gerçek dosya
//! güveni (ACL, LocalService, yönetici olmayan kullanıcı) Windows CI'da
//! `ci/p2a-parent-policy.ps1` ile sınanır.

use agent_core::handler::SessionHandler;
use agent_core::{AgentState, ConnectionLimits, ScreenTimeService};
use ipc_protocol::{
    CommandType, ErrorCode, Payload, PolicyAdminStatus, PolicyChangeOutcome, PolicyPreview,
    PolicyRules, PolicySource, PolicyVerdict, PolicyWriteGate, Request, RunMode,
};
use policy_admin::request::encode_request;
use policy_admin::POLICY_DB_FILE_NAME;
use restriction_control::security::SecurityRejection;
use restriction_control::FileError;
use screen_time::store::DB_FILE_NAME;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_agent::policy_admin::{ParentPolicyConfig, PolicyRequestSource};
use windows_agent::screen_time::{ScreenTimeConfig, ScreenTimeRuntime};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "kindora-p2a-{}-{}-{name}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Güven denetiminden geçmiş (ya da geçmemiş) istek dosyasının yerine geçer.
#[derive(Debug, Default)]
struct Scripted(Mutex<Option<Result<Vec<u8>, FileError>>>);

impl Scripted {
    fn put(&self, request_id: u64, base: u32, rules: &PolicyRules) {
        *self.0.lock().unwrap() = Some(Ok(encode_request(request_id, base, rules).into_bytes()));
    }
    fn raw(&self, bytes: &[u8]) {
        *self.0.lock().unwrap() = Some(Ok(bytes.to_vec()));
    }
    fn fail(&self, e: FileError) {
        *self.0.lock().unwrap() = Some(Err(e));
    }
    fn clear(&self) {
        *self.0.lock().unwrap() = None;
    }
}

impl PolicyRequestSource for Scripted {
    fn load(&self) -> Result<Option<Vec<u8>>, FileError> {
        match self.0.lock().unwrap().clone() {
            None => Ok(None),
            Some(Ok(b)) => Ok(Some(b)),
            Some(Err(e)) => Err(e),
        }
    }
}

/// Örnek ebeveyn kuralları: hafta içi 2 sa, hafta sonu 3 sa; 45 dk'da 10 dk mola.
fn rules() -> PolicyRules {
    serde_json::from_str(
        r#"{"daily_limit_secs":7200,"weekday_limit_secs":7200,"weekend_limit_secs":10800,
            "break_interval_secs":2700,"break_duration_secs":600,
            "first_warning_secs":300,"final_warning_secs":60,"idle_threshold_secs":300}"#,
    )
    .unwrap()
}

fn wait_until(what: &str, max: Duration, mut cond: impl FnMut() -> bool) {
    let start = Instant::now();
    while start.elapsed() < max {
        if cond() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timeout: {what}");
}

struct Agent {
    shutdown: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
    rt: Arc<ScreenTimeRuntime>,
    state: AgentState,
    handler: SessionHandler,
    next_id: u32,
}

impl Agent {
    fn start(
        dir: Option<&Path>,
        source: Option<Arc<Scripted>>,
        dev_policy: Option<PathBuf>,
    ) -> Agent {
        let mut cfg = ScreenTimeConfig::new(dir.map(Path::to_path_buf), dev_policy);
        cfg.tick = Duration::from_millis(40);
        cfg.policy_check_every = Duration::from_millis(100);
        cfg.parent_policy = source.map(|s| ParentPolicyConfig {
            source: s,
            poll_every: Duration::from_millis(60),
        });
        let shutdown = Arc::new(AtomicBool::new(false));
        let (rt, handle) = windows_agent::screen_time::start(cfg, shutdown.clone());
        let state = AgentState::new(RunMode::Console)
            .with_screen_time(rt.clone())
            .with_restriction(rt.clone())
            .with_policy_admin(rt.clone());
        let mut agent = Agent {
            shutdown,
            handle: Some(handle),
            rt,
            state,
            handler: SessionHandler::new(ConnectionLimits::default()),
            next_id: 0,
        };
        wait_until("agent durumu", Duration::from_secs(20), || {
            agent.rt.status().is_some()
        });
        wait_until("politika durumu", Duration::from_secs(20), || {
            agent.try_policy().is_some()
        });
        agent
    }

    fn ask(&mut self, mut req: Request) -> ipc_protocol::Response {
        self.next_id += 1;
        req.message_id = format!("t-{}", self.next_id);
        // Uzun testlerde bağlantı hata bütçesi dolmasın: her istek yeni bağlantı.
        self.handler = SessionHandler::new(ConnectionLimits::default());
        self.handler
            .handle(&self.state, &serde_json::to_vec(&req).unwrap())
            .0
    }

    fn try_policy(&mut self) -> Option<PolicyAdminStatus> {
        match self.ask(Request::new("x", CommandType::GetPolicy)).payload {
            Some(Payload::PolicyAdmin(s)) => Some(*s),
            _ => None,
        }
    }

    fn policy(&mut self) -> PolicyAdminStatus {
        self.try_policy().expect("GET_POLICY answered")
    }

    fn preview(&mut self, draft: &PolicyRules) -> PolicyPreview {
        match self
            .ask(Request::preview_policy("x", draft.clone()))
            .payload
        {
            Some(Payload::PolicyPreview(p)) => *p,
            other => panic!("unexpected {other:?}"),
        }
    }

    /// Son isteğin sonucu görünene kadar bekler.
    fn wait_request(&mut self, request_id: u64) -> PolicyAdminStatus {
        let mut last = None;
        wait_until("istek sonucu", Duration::from_secs(20), || {
            last = self.try_policy();
            last.as_ref()
                .and_then(|s| s.last_request.as_ref())
                .is_some_and(|r| r.request_id == request_id)
        });
        last.unwrap()
    }

    fn stop(mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            h.join().unwrap();
        }
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn events(dir: &Path, kind: &str) -> i64 {
    let conn = rusqlite::Connection::open(dir.join(DB_FILE_NAME)).unwrap();
    conn.query_row(
        "SELECT count(*) FROM lifecycle_events WHERE kind = ?1",
        [kind],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn by_default_the_gate_is_closed_and_nothing_is_read_or_created() {
    let t = TempDir::new("default");
    // Kapı kapalıyken klasöre bırakılan bir istek dosyası hiçbir şey yapmaz.
    std::fs::write(
        t.0.join(policy_admin::REQUEST_FILE_NAME),
        encode_request(1, 0, &rules()),
    )
    .unwrap();
    let mut agent = Agent::start(Some(&t.0), None, None);
    std::thread::sleep(Duration::from_millis(400));
    let s = agent.policy();
    assert_eq!(s.write_gate, PolicyWriteGate::Disabled);
    assert_eq!(s.gate_detail.as_deref(), Some("not_enabled"));
    assert_eq!(s.source, PolicySource::BuiltinDefault);
    assert_eq!(
        (s.base_revision, s.managed.clone(), s.last_request.clone()),
        (0, None, None)
    );
    assert!(s.history.is_empty());
    // Yürürlükteki (varsayılan) kurallar yine okunabilir; önizleme çalışır.
    assert_eq!(s.rules.daily_limit_secs, 7200);
    assert_eq!(s.rules.break_interval_secs, 1800);
    assert!(agent.preview(&rules()).valid);
    assert_eq!(
        agent.rt.status().unwrap().policy.source,
        PolicySource::BuiltinDefault
    );
    agent.stop();
    assert!(
        !t.0.join(POLICY_DB_FILE_NAME).exists(),
        "politika deposu açılmadı"
    );
    assert_eq!(events(&t.0, "PARENT_POLICY_GATE"), 0);
    assert_eq!(events(&t.0, "PARENT_POLICY_APPLIED"), 0);
}

#[test]
fn a_trusted_request_is_applied_to_the_engine_and_survives_a_restart() {
    let t = TempDir::new("apply");
    let source = Arc::new(Scripted::default());
    let mut agent = Agent::start(Some(&t.0), Some(source.clone()), None);
    let s = agent.policy();
    assert_eq!(s.write_gate, PolicyWriteGate::DevAdminFile);
    assert_eq!(
        (s.base_revision, s.source),
        (0, PolicySource::BuiltinDefault)
    );

    source.put(1001, 0, &rules());
    let s = agent.wait_request(1001);
    let last = s.last_request.clone().unwrap();
    assert_eq!(last.outcome, PolicyChangeOutcome::Applied);
    assert_eq!((last.from_revision, last.to_revision), (0, 1));
    assert_eq!(last.authority, "DEV_ADMIN_FILE");
    let meta = s.managed.clone().unwrap();
    assert_eq!((meta.revision, s.base_revision), (1, 1));
    assert_eq!(meta.policy_id.len(), 32);
    assert_eq!((meta.device_id, meta.child_id), (None, None));
    assert_eq!(s.source, PolicySource::ParentLocal);
    assert_eq!(s.rules, rules());

    // Motor aynı politikayı uyguluyor: kaynak, sürüm, mola kuralları.
    wait_until("motor politikayı aldı", Duration::from_secs(10), || {
        agent.rt.status().unwrap().policy.source == PolicySource::ParentLocal
    });
    let st = agent.rt.status().unwrap();
    assert_eq!(
        (st.policy.version, st.policy.break_interval_secs),
        (1, 2700)
    );
    let e = st.evaluation.unwrap();
    assert!(e.limit_secs == 7200 || e.limit_secs == 10_800);
    assert_eq!(e.enforcement, ipc_protocol::PolicyEnforcement::DisplayOnly);

    // İkinci değişiklik; istek dosyası kaldırılsa da politika kalır.
    let mut changed = rules();
    changed.break_duration_secs = 900;
    source.put(1002, 1, &changed);
    let s = agent.wait_request(1002);
    assert_eq!(s.base_revision, 2);
    source.clear();
    let policy_id = s.managed.unwrap().policy_id;
    agent.stop();

    // Yeniden başlatma: aynı politika, aynı kimlik, aynı geçmiş; istek yok.
    let mut agent = Agent::start(Some(&t.0), Some(source.clone()), None);
    let s = agent.policy();
    assert_eq!(s.base_revision, 2);
    assert_eq!(s.managed.clone().unwrap().policy_id, policy_id);
    assert_eq!(s.rules.break_duration_secs, 900);
    assert_eq!(s.history.len(), 2);
    assert_eq!(s.last_request.clone().unwrap().request_id, 1002);
    let st = agent.rt.status().unwrap();
    assert_eq!(
        (st.policy.source, st.policy.version),
        (PolicySource::ParentLocal, 2)
    );
    // Eski istek dosyası yeniden görünse de tekrar uygulanmaz.
    source.put(1002, 1, &rules());
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(agent.policy().base_revision, 2);
    agent.stop();

    assert_eq!(events(&t.0, "PARENT_POLICY_APPLIED"), 2);
    assert_eq!(events(&t.0, "PARENT_POLICY_GATE"), 2);
    // Kullanım veritabanının şeması değişmedi; politika kendi dosyasında.
    let conn = rusqlite::Connection::open(t.0.join(DB_FILE_NAME)).unwrap();
    let v: u32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 1);
    let policy_rows: i64 = conn
        .query_row("SELECT count(*) FROM policy_state", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        policy_rows, 0,
        "yönetilen politika DEV politika kaydına yazılmaz"
    );
    assert!(t.0.join(POLICY_DB_FILE_NAME).exists());
}

#[test]
fn untrusted_invalid_and_conflicting_requests_keep_the_previous_policy() {
    let t = TempDir::new("reject");
    let source = Arc::new(Scripted::default());
    let mut agent = Agent::start(Some(&t.0), Some(source.clone()), None);
    source.put(1, 0, &rules());
    agent.wait_request(1);
    let before = agent.policy();

    // 1) Dosya yönetici olmayan biri tarafından yazılabilir: güvenilmez.
    source.fail(FileError::FileInsecure(SecurityRejection::UntrustedOwner {
        sid: "S-1-5-21-1-2-3-1001".into(),
    }));
    wait_until("güvenilmez dosya kaydı", Duration::from_secs(10), || {
        agent
            .policy()
            .last_request
            .is_some_and(|r| r.outcome == PolicyChangeOutcome::RejectedUntrusted)
    });
    let s = agent.policy();
    let r = s.last_request.clone().unwrap();
    assert_eq!(
        (r.request_id, r.code.as_deref()),
        (0, Some("file_insecure"))
    );
    assert_eq!((s.base_revision, &s.rules), (1, &before.rules));
    // Aynı hata her denetimde yeniden kaydedilmez.
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(agent.policy().history.len(), 2);

    // 2) Klasör güvenilmez.
    source.fail(FileError::DirInsecure(SecurityRejection::NullDacl));
    wait_until(
        "güvenilmez klasör kaydı",
        Duration::from_secs(10),
        || agent.policy().last_request.and_then(|r| r.code) == Some("dir_insecure".into()),
    );

    // 3) Ayrıştırılamayan dosya.
    source.raw(b"{ not json");
    wait_until("bozuk dosya kaydı", Duration::from_secs(10), || {
        agent.policy().last_request.and_then(|r| r.code) == Some("request_parse_error".into())
    });

    // 4) Geçersiz kurallar.
    let mut bad = rules();
    bad.weekend_limit_secs = Some(999_999);
    source.put(2, 1, &bad);
    let s = agent.wait_request(2);
    let r = s.last_request.clone().unwrap();
    assert_eq!(r.outcome, PolicyChangeOutcome::RejectedInvalid);
    assert_eq!(r.code.as_deref(), Some("schedule_limit_secs_out_of_range"));

    // 5) Eski sürüme dayanan istek (eşzamanlı düzenleme).
    source.put(3, 0, &rules());
    let s = agent.wait_request(3);
    assert_eq!(
        s.last_request.clone().unwrap().outcome,
        PolicyChangeOutcome::RejectedConflict
    );

    // Hiçbiri politikayı ya da motoru değiştirmedi.
    assert_eq!((s.base_revision, &s.rules), (1, &before.rules));
    assert_eq!(s.managed, before.managed);
    let st = agent.rt.status().unwrap();
    assert_eq!(
        (st.policy.source, st.policy.version),
        (PolicySource::ParentLocal, 1)
    );
    assert_eq!(s.history.len(), ipc_protocol::MAX_POLICY_HISTORY);
    assert_eq!(s.history[0].request_id, 3);

    // Meşgul dosya geçicidir: kayıt üretmez, sonra okunur.
    source.fail(FileError::FileBusy);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(agent.policy().last_request.unwrap().request_id, 3);
    let mut ok = rules();
    ok.daily_limit_secs = 3600;
    source.put(4, 1, &ok);
    let s = agent.wait_request(4);
    assert_eq!((s.base_revision, s.rules.daily_limit_secs), (2, 3600));
    agent.stop();
    assert_eq!(events(&t.0, "PARENT_POLICY_APPLIED"), 2);
    assert_eq!(events(&t.0, "PARENT_POLICY_REJECTED"), 5);
}

#[test]
fn the_preview_uses_the_agents_evaluation_and_changes_nothing() {
    let t = TempDir::new("preview");
    let source = Arc::new(Scripted::default());
    let mut agent = Agent::start(Some(&t.0), Some(source.clone()), None);
    let before = agent.policy();
    let status_before = agent.rt.status().unwrap();

    let p = agent.preview(&rules());
    assert!(p.valid);
    assert_eq!((p.error.clone(), p.error_detail.clone()), (None, None));
    let e = p.evaluation.clone().unwrap();
    assert_eq!(e.validate(), Ok(()));
    assert_eq!(e.used_secs, status_before.today.active_secs);
    assert_eq!(
        e.weekday,
        status_before.evaluation.as_ref().unwrap().weekday
    );
    let week = p.week.clone().unwrap();
    assert_eq!(week.len(), 7);
    assert_eq!((week[0].limit_secs, week[4].limit_secs), (7200, 7200));
    assert_eq!((week[5].limit_secs, week[6].limit_secs), (10_800, 10_800));
    assert_eq!(
        e.limit_secs,
        u64::from(week[usize::from(e.weekday) - 1].limit_secs)
    );
    assert_eq!(p.next_break_in_secs, Some(2700));

    // İzinli saat hiç yoksa: önizleme "izinli saat dışı" der.
    let mut closed = rules();
    closed.schedule = Some(
        ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]
            .iter()
            .map(|d| {
                (
                    (*d).to_owned(),
                    ipc_protocol::DayRules {
                        limit_secs: None,
                        allowed_hours: Some(vec![]),
                    },
                )
            })
            .collect(),
    );
    let p = agent.preview(&closed);
    assert!(p.valid);
    let e = p.evaluation.unwrap();
    assert_eq!(e.verdict, PolicyVerdict::OutsideAllowedHours);
    assert_eq!(e.usable_now_secs, 0);
    assert_eq!(p.week.unwrap()[2].windows, Some(vec![]));

    // Geçersiz taslak: hata kodu, değerlendirme yok.
    let mut bad = rules();
    bad.break_duration_secs = 1;
    let p = agent.preview(&bad);
    assert!(!p.valid);
    assert_eq!(p.error.as_deref(), Some("break_duration_secs_out_of_range"));
    assert!(p.evaluation.is_none() && p.week.is_none());

    // Önizleme hiçbir şeyi değiştirmedi ve kayda geçmedi.
    let after = agent.policy();
    assert_eq!((after.base_revision, &after.rules), (0, &before.rules));
    assert!(after.history.is_empty() && after.last_request.is_none());
    assert_eq!(agent.rt.status().unwrap().policy, status_before.policy);
    // Taslaksız önizleme ve yazma denemesi geçersiz istektir.
    let r = agent.ask(Request::new("x", CommandType::PreviewPolicy));
    assert_eq!(r.error_code, Some(ErrorCode::InvalidMessage));
    agent.stop();
    assert_eq!(events(&t.0, "PARENT_POLICY_APPLIED"), 0);
    assert_eq!(events(&t.0, "PARENT_POLICY_REJECTED"), 0);
}

#[test]
fn a_managed_policy_takes_precedence_over_the_dev_file_only_while_the_gate_is_open() {
    let t = TempDir::new("precedence");
    let dev = t.0.join("kindora-dev-policy.json");
    std::fs::write(
        &dev,
        r#"{"kind":"kindora-dev-policy","dev_only":true,"version":5,
            "daily_limit_secs":600,"break_interval_secs":180,"break_duration_secs":60,
            "first_warning_secs":60,"final_warning_secs":20,"idle_threshold_secs":60}"#,
    )
    .unwrap();
    let source = Arc::new(Scripted::default());
    let mut agent = Agent::start(Some(&t.0), Some(source.clone()), Some(dev.clone()));
    // Yönetilen kayıt yokken DEV dosyası yürürlükte ve panelde görünür.
    let s = agent.policy();
    assert_eq!((s.source, s.base_revision), (PolicySource::DevFile, 0));
    assert_eq!(s.rules.daily_limit_secs, 600);

    source.put(1, 0, &rules());
    let s = agent.wait_request(1);
    assert_eq!(
        (s.source, s.rules.daily_limit_secs),
        (PolicySource::ParentLocal, 7200)
    );
    wait_until("motor", Duration::from_secs(10), || {
        agent.rt.status().unwrap().daily_limit_secs != 600
    });
    agent.stop();

    // Kapı kapalı başlatılırsa yönetilen kayıt kullanılmaz ve depoya dokunulmaz.
    let stamp = std::fs::metadata(t.0.join(POLICY_DB_FILE_NAME))
        .unwrap()
        .len();
    let mut agent = Agent::start(Some(&t.0), None, Some(dev));
    let s = agent.policy();
    assert_eq!(s.write_gate, PolicyWriteGate::Disabled);
    assert_eq!(
        (s.source, s.rules.daily_limit_secs),
        (PolicySource::DevFile, 600)
    );
    assert_eq!(agent.rt.status().unwrap().daily_limit_secs, 600);
    agent.stop();
    assert_eq!(
        std::fs::metadata(t.0.join(POLICY_DB_FILE_NAME))
            .unwrap()
            .len(),
        stamp
    );
}

#[test]
fn without_a_usable_store_the_gate_is_unavailable_and_requests_are_ignored() {
    // Kalıcı depo yok.
    let source = Arc::new(Scripted::default());
    source.put(1, 0, &rules());
    let mut agent = Agent::start(None, Some(source.clone()), None);
    std::thread::sleep(Duration::from_millis(300));
    let s = agent.policy();
    assert_eq!(s.write_gate, PolicyWriteGate::Unavailable);
    assert_eq!(s.gate_detail.as_deref(), Some("no_persistent_store"));
    assert_eq!(
        (s.base_revision, s.source),
        (0, PolicySource::BuiltinDefault)
    );
    assert!(s.last_request.is_none());
    agent.stop();

    // Bozuk politika deposu: silinmez, kapı kullanılamaz, ölçüm sürer.
    let t = TempDir::new("corrupt");
    std::fs::write(
        t.0.join(POLICY_DB_FILE_NAME),
        b"definitely not a sqlite file....",
    )
    .unwrap();
    let mut agent = Agent::start(Some(&t.0), Some(source.clone()), None);
    std::thread::sleep(Duration::from_millis(300));
    let s = agent.policy();
    assert_eq!(s.write_gate, PolicyWriteGate::Unavailable);
    assert_eq!(s.gate_detail.as_deref(), Some("policy_store_corrupt"));
    assert_eq!(s.source, PolicySource::BuiltinDefault);
    assert!(agent.rt.status().unwrap().storage.persistent);
    agent.stop();
    assert_eq!(
        std::fs::read(t.0.join(POLICY_DB_FILE_NAME)).unwrap(),
        b"definitely not a sqlite file...."
    );

    // Dosya güveninin doğrulanamadığı platform: kapı kullanılamaz.
    let t = TempDir::new("unsupported");
    source.fail(FileError::Unsupported);
    let mut agent = Agent::start(Some(&t.0), Some(source), None);
    wait_until("kapı kapandı", Duration::from_secs(10), || {
        agent.policy().write_gate == PolicyWriteGate::Unavailable
    });
    assert_eq!(
        agent.policy().gate_detail.as_deref(),
        Some("unsupported_platform")
    );
    agent.stop();
}
