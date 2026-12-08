//! Kullanım süresi motoru (P1.C) — gerçek `kindora-agent` (console) ve
//! `kindora-helper` süreçleriyle uçtan uca.
//!
//! Sınanan: helper köprüsünün `GET_SCREEN_TIME` verisini taşıması, DEV
//! politika dosyasının agent tarafında doğrulanması ve sürümlenmesi (geçerli /
//! bozuk / geri alma), SQLite kayıtlarının yeniden başlatmada korunması ve
//! sürelerin iki kez sayılmaması.
//!
//! DOĞRULAMAZ: gerçek kullanıcı etkinliği (CI'da klavye/fare yok), oturum
//! kilidi, uyku/uyanma, LocalService servisi (CI betiği ayrıca dener). Bu
//! durumlar `screen-time` crate'inin benzetim testlerinde ve Lenovo kabulünde.

use ipc_protocol::bridge::{decode_bridge_event, BridgeEvent};
use ipc_protocol::{decode_response, Payload, PolicySource, PolicyStatus, ScreenTimeStatus};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// Windows'ta bütün agent'lar aynı adlandırılmış boruyu kullanır; bu dosyadaki
/// testler aynı anda agent başlatırsa birbirinin agent'ına bağlanır. Her test
/// bu kilidi tutarak sırayla çalışır (Unix'te de zararsızdır). Zehirlenmiş
/// kilit (önceki test paniği) sonraki testi engellemez.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn agent_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_kindora-agent"))
}

fn helper_bin() -> PathBuf {
    let p = agent_bin().with_file_name(format!("kindora-helper{}", std::env::consts::EXE_SUFFIX));
    assert!(
        p.exists(),
        "önce `cargo build --workspace`: {}",
        p.display()
    );
    p
}

#[cfg(unix)]
fn transport_args(dir: &Path) -> Vec<String> {
    vec!["--socket".into(), dir.join("a.sock").display().to_string()]
}

#[cfg(windows)]
fn transport_args(_dir: &Path) -> Vec<String> {
    Vec::new()
}

fn policy_json(version: u32, interval: u32) -> String {
    format!(
        r#"{{"kind":"kindora-dev-policy","dev_only":true,"version":{version},
            "daily_limit_secs":600,"break_interval_secs":{interval},"break_duration_secs":30,
            "first_warning_secs":60,"final_warning_secs":20,"idle_threshold_secs":60,
            "note":"CI e2e"}}"#
    )
}

/// Test başarısız olsa (panik) bile alt süreci sonlandırır ve sınırlı süre
/// bekler. Yetim süreç, test çalıştırıcısının çıktı borusunu açık tutup CI
/// adımını askıda bırakabilir (BUG-012). Yalnız bu testin başlattığı süreç
/// hedeflenir.
fn reap(child: &mut Child) {
    if child.try_wait().ok().flatten().is_some() {
        return;
    }
    let _ = child.kill();
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

// ---- OBS-014 tanılaması (yalnız test) -------------------------------------
//
// Agent ve köprünün stderr çıktısı ile köprü olayları, test sürecine göre
// zaman damgasıyla toplanır. Borular ayrı iş parçacıklarında sürekli
// boşaltılır (dolu boru alt süreci bloke etmesin). Kayıtlar yalnız süreç ve
// bağlantı olaylarıdır; kullanıcı verisi veya gizli bilgi içermez.

static T0: OnceLock<Instant> = OnceLock::new();

/// Test sürecinin ilk çağrısından bu yana geçen süre (ms).
fn ms() -> u64 {
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64
}

#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<(u64, String)>>>);

impl Lines {
    fn drain(stream: impl Read + Send + 'static) -> Lines {
        let lines = Lines::default();
        let sink = lines.clone();
        thread::spawn(move || {
            for line in BufReader::new(stream).lines().map_while(Result::ok) {
                sink.0.lock().unwrap().push((ms(), line));
            }
        });
        lines
    }

    fn snapshot(&self) -> Vec<(u64, String)> {
        self.0.lock().unwrap().clone()
    }

    /// `event=<name>` satırları.
    fn events(&self, name: &str) -> Vec<(u64, String)> {
        let key = format!("event={name} ");
        self.snapshot()
            .into_iter()
            .filter(|(_, l)| format!("{l} ").contains(&key))
            .collect()
    }
}

/// `anahtar=değer` alanı; boşluk içeren değerler tırnaklıdır.
fn field(line: &str, key: &str) -> Option<String> {
    let start = line.find(&format!(" {key}="))? + key.len() + 2;
    let rest = &line[start..];
    if let Some(quoted) = rest.strip_prefix('"') {
        let mut out = String::new();
        let mut escaped = false;
        for c in quoted.chars() {
            match (escaped, c) {
                (true, c) => {
                    out.push(c);
                    escaped = false;
                }
                (false, '\\') => escaped = true,
                (false, '"') => return Some(out),
                (false, c) => out.push(c),
            }
        }
        Some(out)
    } else {
        Some(rest.split_whitespace().next().unwrap_or("").to_string())
    }
}

/// Bir bağlantı kopmasının nedeni: agent'ın kaydettiği sonuç ile köprünün
/// bildirdiği neden birlikte değerlendirilir. Agent'ın kendi kararı
/// (hata bütçesi, boşta kalma, çerçeve hatası) köprünün gördüğünden önceliklidir.
fn classify_disconnect(agent_outcome: Option<&str>, bridge_reason: Option<&str>) -> &'static str {
    let reason = bridge_reason.unwrap_or("");
    match agent_outcome {
        Some(o) if o.starts_with("TooManyErrors") => "agent_error_budget",
        Some(o) if o.starts_with("IdleTimeout") => "agent_idle_timeout",
        Some(o) if o.starts_with("MessageTooLarge") => "agent_frame_desync",
        Some(o) if o.starts_with("Shutdown") => "agent_shutdown",
        Some(o) if o.starts_with("Unauthorized") => "agent_unauthorized",
        _ if reason.contains("response timeout") => "helper_response_timeout",
        _ if reason.contains("protocol") => "helper_protocol_error",
        Some(o) if o.starts_with("Broken") => "agent_broken_stream",
        Some(o) if o.starts_with("PeerClosed") => "helper_closed",
        _ if reason.contains("closed") => "agent_closed_no_record",
        _ if reason.contains("connect failed") => "agent_not_listening",
        _ => "unknown",
    }
}

/// Test başarısız olursa (panik) toplanan tanılamayı yazdırır.
#[derive(Default)]
struct Diag {
    sources: Mutex<Vec<(String, Lines)>>,
    events: Mutex<Option<Events>>,
    notes: Mutex<Vec<String>>,
}

type Events = Arc<Mutex<Vec<(u64, BridgeEvent)>>>;

impl Diag {
    fn agent(&self, name: &str, agent: &Agent) {
        self.sources
            .lock()
            .unwrap()
            .push((name.to_string(), agent.log.clone()));
    }

    fn bridge(&self, bridge: &Bridge) {
        self.sources
            .lock()
            .unwrap()
            .push(("bridge".to_string(), bridge.log.clone()));
        *self.events.lock().unwrap() = Some(bridge.events.clone());
    }

    fn note(&self, text: String) {
        self.notes
            .lock()
            .unwrap()
            .push(format!("t={} {text}", ms()));
    }

    fn report(&self) -> String {
        let mut out =
            String::from("\n==== OBS-014 tanılama dökümü (t = test sürecine göre ms) ====\n");
        for n in self.notes.lock().unwrap().iter() {
            out.push_str(&format!("not: {n}\n"));
        }
        let sources = self.sources.lock().unwrap();
        let mut outcomes: Vec<String> = Vec::new();
        for (name, lines) in sources.iter() {
            let all = lines.snapshot();
            out.push_str(&format!("-- {name} stderr ({} satır) --\n", all.len()));
            for (t, l) in all.iter().rev().take(120).rev() {
                out.push_str(&format!("  t={t} {l}\n"));
            }
            if name != "bridge" {
                out.push_str(&format!(
                    "  bağlantı sayısı: açılan={} kapanan={}\n",
                    lines.events("client_connected").len(),
                    lines.events("client_disconnected").len()
                ));
                outcomes.extend(
                    lines
                        .events("client_disconnected")
                        .iter()
                        .filter_map(|(_, l)| field(l, "outcome")),
                );
            }
        }
        if let Some(events) = self.events.lock().unwrap().as_ref() {
            out.push_str("-- köprü olayları --\n");
            let mut drops = 0usize;
            let mut connected = false;
            for (t, e) in events.lock().unwrap().iter() {
                match e {
                    BridgeEvent::Snapshot(s) => out.push_str(&format!(
                        "  t={t} snapshot screen_time={} rtt_ms={} restriction={}\n",
                        if s.screen_time.is_some() {
                            "var"
                        } else {
                            "yok"
                        },
                        s.round_trip_ms,
                        s.restriction
                            .as_ref()
                            .map(|r| r.state.as_str())
                            .unwrap_or("-")
                    )),
                    BridgeEvent::Link {
                        state,
                        attempt,
                        reason,
                        ..
                    } => {
                        out.push_str(&format!(
                            "  t={t} link {state:?} attempt={attempt} reason={}\n",
                            reason.as_deref().unwrap_or("-")
                        ));
                        let was_connected = connected;
                        if *state == ipc_protocol::bridge::LinkState::Connected {
                            connected = true;
                        } else if reason.is_some() {
                            connected = false;
                        }
                        if let (true, Some(r)) = (was_connected, reason) {
                            out.push_str(&format!(
                                "    KOPMA #{} sınıflandırma: {} (agent sonucu: {})\n",
                                drops + 1,
                                classify_disconnect(
                                    outcomes.get(drops).map(String::as_str),
                                    Some(r)
                                ),
                                outcomes
                                    .get(drops)
                                    .map(String::as_str)
                                    .unwrap_or("kayıt yok")
                            ));
                            drops += 1;
                        }
                    }
                    other => out.push_str(&format!("  t={t} {other:?}\n")),
                }
            }
        }
        out.push_str("==== döküm sonu ====\n");
        out
    }
}

impl Drop for Diag {
    fn drop(&mut self) {
        if thread::panicking() {
            // Boşaltma iş parçacıkları son satırları yetiştirsin.
            thread::sleep(Duration::from_millis(300));
            eprintln!("{}", self.report());
        }
    }
}

struct Agent {
    child: Child,
    log: Lines,
}

impl Drop for Agent {
    fn drop(&mut self) {
        reap(&mut self.child);
    }
}

impl Agent {
    fn start(dir: &Path) -> Agent {
        Agent::start_with(dir, &[])
    }

    fn start_with(dir: &Path, extra: &[&str]) -> Agent {
        let mut args = vec!["console".to_string()];
        args.extend(extra.iter().map(|s| s.to_string()));
        args.extend(transport_args(dir));
        args.extend([
            "--data-dir".into(),
            dir.join("data").display().to_string(),
            "--dev-policy".into(),
            dir.join("policy.json").display().to_string(),
        ]);
        let mut child = Command::new(agent_bin())
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("agent spawn");
        let log = Lines::drain(child.stderr.take().unwrap());
        Agent { child, log }
    }

    fn id(&self) -> u32 {
        self.child.id()
    }

    /// Süreci belirtilen süre boyunca dondurur (yanıt veremez), sonra sürdürür.
    /// Yalnız bu testin başlattığı süreç hedeflenir.
    fn freeze_for(&self, d: Duration) {
        #[cfg(unix)]
        {
            // SAFETY: kendi alt sürecimize sinyal.
            unsafe { libc::kill(self.id() as i32, libc::SIGSTOP) };
            thread::sleep(d);
            // SAFETY: aynı.
            unsafe { libc::kill(self.id() as i32, libc::SIGCONT) };
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            #[link(name = "ntdll")]
            extern "system" {
                fn NtSuspendProcess(process: *mut core::ffi::c_void) -> i32;
                fn NtResumeProcess(process: *mut core::ffi::c_void) -> i32;
            }
            let handle = self.child.as_raw_handle() as *mut core::ffi::c_void;
            // SAFETY: kendi alt sürecimizin geçerli tanıtıcısı.
            assert_eq!(unsafe { NtSuspendProcess(handle) }, 0, "NtSuspendProcess");
            thread::sleep(d);
            // SAFETY: aynı.
            assert_eq!(unsafe { NtResumeProcess(handle) }, 0, "NtResumeProcess");
        }
    }

    fn stop(mut self) {
        #[cfg(unix)]
        {
            // SAFETY: kendi alt sürecimize sinyal; SIGINT → düzgün kapanış + son kayıt.
            unsafe { libc::kill(self.child.id() as i32, libc::SIGINT) };
        }
        #[cfg(windows)]
        {
            // Konsola Ctrl+C gönderilemez; sonlandırma = beklenmedik kapanış
            // (son kayıttan sonraki ≤15 sn kaybolabilir, iki kez sayılmaz).
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}

struct Bridge {
    child: Child,
    stdin: Option<ChildStdin>,
    events: Events,
    log: Lines,
}

impl Drop for Bridge {
    fn drop(&mut self) {
        // stdin kapanınca köprü kendiliğinden çıkar; çıkmazsa sonlandırılır.
        drop(self.stdin.take());
        reap(&mut self.child);
    }
}

impl Bridge {
    fn spawn(dir: &Path) -> Bridge {
        let mut args = vec!["bridge".to_string()];
        args.extend(transport_args(dir));
        let mut child = Command::new(helper_bin())
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("bridge spawn");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let log = Lines::drain(child.stderr.take().unwrap());
        let events: Events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let event = decode_bridge_event(&line).expect("valid event");
                sink.lock().unwrap().push((ms(), event));
            }
        });
        Bridge {
            child,
            stdin,
            events,
            log,
        }
    }

    fn wait_screen_time(
        &self,
        what: &str,
        timeout: Duration,
        pred: impl Fn(&ScreenTimeStatus) -> bool,
    ) -> ScreenTimeStatus {
        let t = Instant::now();
        while t.elapsed() < timeout {
            let found = self
                .events
                .lock()
                .unwrap()
                .iter()
                .rev()
                .find_map(|(_, e)| match e {
                    BridgeEvent::Snapshot(s) => s.screen_time.clone().filter(|st| pred(st)),
                    _ => None,
                });
            if let Some(s) = found {
                return *s;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let last = self
            .events
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find_map(|(_, e)| match e {
                BridgeEvent::Snapshot(s) => Some(s.clone()),
                _ => None,
            });
        panic!("{what}: beklenen kullanım süresi durumu gelmedi; son: {last:#?}");
    }

    fn close(mut self) {
        drop(self.stdin.take());
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) {
            if self.child.try_wait().unwrap().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        panic!("köprü kapanmadı");
    }
}

fn one_shot_screen_time(dir: &Path) -> ScreenTimeStatus {
    let mut args = vec!["screen-time".to_string()];
    args.extend(transport_args(dir));
    let t = Instant::now();
    loop {
        let out = Command::new(helper_bin())
            .args(&args)
            .output()
            .expect("helper");
        if out.status.success() {
            let resp = decode_response(&out.stdout).expect("json yanıt");
            match resp.payload {
                Some(Payload::ScreenTime(s)) => return *s,
                other => panic!("beklenmeyen yanıt: {other:?}"),
            }
        }
        assert!(t.elapsed() < Duration::from_secs(15), "agent yanıt vermedi");
        thread::sleep(Duration::from_millis(200));
    }
}

fn total_secs(s: &ScreenTimeStatus) -> u64 {
    s.today.active_secs
        + s.today.idle_secs
        + s.today.locked_secs
        + s.today.suspended_secs
        + s.today.unknown_secs
}

fn count_events(db: &Path, kind: &str) -> i64 {
    let conn = rusqlite::Connection::open(db).unwrap();
    conn.query_row(
        "SELECT COUNT(*) FROM lifecycle_events WHERE kind = ?1",
        [kind],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn screen_time_policy_persistence_and_restart() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("ks-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let policy = dir.join("policy.json");
    std::fs::write(&policy, policy_json(1, 120)).unwrap();

    // 1. Agent + köprü: kullanım süresi verisi masaüstüne ulaşır.
    let agent = Agent::start(&dir);
    let bridge = Bridge::spawn(&dir);
    let st = bridge.wait_screen_time("başlangıç", Duration::from_secs(20), |s| {
        s.policy.source == PolicySource::DevFile && s.storage.persistent
    });
    eprintln!(
        "ölçüm kaynağı: {:?} durum: {:?} neden: {:?}",
        st.measurement.source, st.state, st.measurement.unknown_reason
    );
    assert_eq!(st.policy.version, 1);
    assert_eq!(st.policy.break_interval_secs, 120);
    assert_eq!(st.daily_limit_secs, 600);
    assert!(st.remaining_secs <= 600);
    assert!(!st.limit_reached || st.today.active_secs >= 600);

    // 2. Bozuk politika: son geçerli korunur.
    std::fs::write(&policy, b"{ bozuk").unwrap();
    let st = bridge.wait_screen_time("bozuk politika", Duration::from_secs(15), |s| {
        s.policy.status == PolicyStatus::InvalidKeptLast
    });
    assert_eq!(st.policy.break_interval_secs, 120);

    // 3. Aynı sürümde farklı içerik: geri alma reddedilir.
    std::fs::write(&policy, policy_json(1, 300)).unwrap();
    bridge.wait_screen_time("sürüm reddi", Duration::from_secs(15), |s| {
        s.policy.status == PolicyStatus::VersionRejected && s.policy.break_interval_secs == 120
    });

    // 4. Yeni sürüm uygulanır.
    std::fs::write(&policy, policy_json(2, 300)).unwrap();
    let st = bridge.wait_screen_time("yeni sürüm", Duration::from_secs(15), |s| {
        s.policy.status == PolicyStatus::Ok && s.policy.version == 2
    });
    assert_eq!(st.policy.break_interval_secs, 300);
    // Kayıt aralığından fazla bekle: süreler SQLite'a yazılsın.
    thread::sleep(Duration::from_secs(16));
    let before = one_shot_screen_time(&dir);
    bridge.close();
    agent.stop();

    let db = dir.join("data").join("kindora.db");
    assert!(db.exists(), "SQLite dosyası oluşmadı");
    assert_eq!(count_events(&db, "AGENT_START"), 1);
    assert_eq!(count_events(&db, "POLICY_APPLIED"), 2);
    assert!(count_events(&db, "POLICY_INVALID") >= 1);
    assert!(count_events(&db, "POLICY_VERSION_REJECTED") >= 1);

    // 5. Yeniden başlatma: kayıtlar korunur, iki kez sayılmaz, politika sürümü kalır.
    let agent = Agent::start(&dir);
    let after = one_shot_screen_time(&dir);
    assert_eq!(after.day, before.day);
    assert_eq!(after.policy.version, 2);
    assert!(after.storage.persistent);
    let (b, a) = (total_secs(&before), total_secs(&after));
    assert!(a + 16 >= b, "kayıtlar kayboldu: önce {b} sn, sonra {a} sn");
    assert!(
        a <= b + 10,
        "süre iki kez sayıldı: önce {b} sn, sonra {a} sn"
    );
    assert!(after.today.active_secs <= before.today.active_secs + 5);
    agent.stop();
    assert_eq!(count_events(&db, "AGENT_START"), 2);
    // Politika dosyası değişmediği için ikinci açılış yeniden uygulamaz.
    assert_eq!(count_events(&db, "POLICY_APPLIED"), 2);

    let _ = std::fs::remove_dir_all(&dir);
}

fn bridge_events(bridge: &Bridge, pred: impl Fn(&BridgeEvent) -> bool) -> usize {
    bridge
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, e)| pred(e))
        .count()
}

/// Köprünün **kurulmuş bir bağlantı için** bildirdiği kopma nedenleri
/// (sırayla). İlk bağlantıdan önceki denemeler (agent henüz dinlemiyor) ve
/// kopukken yinelenen başarısız denemeler kopma sayılmaz.
fn bridge_drop_reasons(bridge: &Bridge) -> Vec<String> {
    use ipc_protocol::bridge::LinkState;
    let mut connected = false;
    let mut out = Vec::new();
    for (_, e) in bridge.events.lock().unwrap().iter() {
        if let BridgeEvent::Link { state, reason, .. } = e {
            match state {
                LinkState::Connected => connected = true,
                LinkState::Disconnected | LinkState::Unauthorized if connected => {
                    connected = false;
                    out.push(reason.clone().unwrap_or_default());
                }
                _ => {}
            }
        }
    }
    out
}

/// Satır bu istemci sürecine mi ait? Unix geliştirme taşımasında eş PID'i
/// bilinmez (`pid=-`); orada bütün bağlantılar sayılır.
fn from_client(line: &str, client_pid: u32) -> bool {
    match field(line, "pid").as_deref() {
        Some("-") => true,
        Some(pid) => pid == client_pid.to_string(),
        None => false,
    }
}

/// Agent'ın belirli bir istemci süreci için kaydettiği kopma sonuçları.
fn agent_outcomes_for(agent: &Agent, client_pid: u32) -> Vec<String> {
    agent
        .log
        .events("client_disconnected")
        .iter()
        .filter(|(_, l)| from_client(l, client_pid))
        .filter_map(|(_, l)| field(l, "outcome"))
        .collect()
}

fn agent_connects_for(agent: &Agent, client_pid: u32) -> usize {
    agent
        .log
        .events("client_connected")
        .iter()
        .filter(|(_, l)| from_client(l, client_pid))
        .count()
}

fn is_connected(e: &BridgeEvent) -> bool {
    matches!(
        e,
        BridgeEvent::Link {
            state: ipc_protocol::bridge::LinkState::Connected,
            ..
        }
    )
}

/// BUG-012: köprü, motor ilk durumunu yayımlamadan bağlanırsa agent
/// `UNAVAILABLE` döner. Köprü bunu kalıcı saymamalı; aynı bağlantıda yeniden
/// sorup kullanım süresini göstermelidir.
#[test]
fn bridge_shows_screen_time_after_a_delayed_engine_start() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("ks-race-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("policy.json"), policy_json(1, 120)).unwrap();
    // Motor, kapı dosyası oluşana kadar durum yayımlamaz: yarış hızdan bağımsızdır.
    let gate = dir.join("engine.gate");
    let gate_arg = gate.display().to_string();
    let gated = ["--dev-engine-start-gate", gate_arg.as_str()];
    let none_snapshots = |b: &Bridge| {
        bridge_events(
            b,
            |e| matches!(e, BridgeEvent::Snapshot(s) if s.screen_time.is_none()),
        )
    };
    let some_snapshots = |b: &Bridge| {
        bridge_events(
            b,
            |e| matches!(e, BridgeEvent::Snapshot(s) if s.screen_time.is_some()),
        )
    };
    let wait = |what: &str, secs: u64, done: &dyn Fn() -> bool| {
        let t = Instant::now();
        while !done() {
            assert!(t.elapsed() < Duration::from_secs(secs), "{what}");
            thread::sleep(Duration::from_millis(20));
        }
    };

    let diag = Diag::default();
    let agent = Agent::start_with(&dir, &gated);
    let bridge = Bridge::spawn(&dir);
    diag.agent("agent#1", &agent);
    diag.bridge(&bridge);

    // 1. Yarış gerçekten oluştu: bağlantı var, agent kullanım süresi için
    //    UNAVAILABLE döndü. Birkaç döngü boyunca da öyle kalıyor.
    wait("motor kapalıyken anlık görüntü gelmedi", 30, &|| {
        none_snapshots(&bridge) >= 3
    });
    assert_eq!(
        some_snapshots(&bridge),
        0,
        "motor kapalıyken kullanım süresi geldi"
    );
    assert_eq!(bridge_events(&bridge, is_connected), 1);
    std::fs::write(&gate, b"go").unwrap();
    let gate_opened = ms();
    diag.note("kapı açıldı (1. agent)".into());
    // 2–3. Sonraki döngülerde, bağlantı kapanmadan kullanım süresi gelir.
    let st = bridge.wait_screen_time("gecikmeli başlangıç", Duration::from_secs(20), |s| {
        s.policy.source == PolicySource::DevFile
    });
    diag.note(format!(
        "ilk kullanım süresi: kapıdan {} ms sonra; agent motoru {} ms sonra serbest",
        ms() - gate_opened,
        agent
            .log
            .events("screen_time_start_released")
            .first()
            .map(|(t, _)| t.saturating_sub(gate_opened).to_string())
            .unwrap_or_else(|| "?".into())
    ));
    assert_eq!(st.policy.version, 1);
    assert_eq!(
        bridge_events(&bridge, is_connected),
        1,
        "köprü yeniden bağlanmadan kurtarmalıydı"
    );
    assert_eq!(
        bridge_events(&bridge, |e| matches!(e, BridgeEvent::Hello { .. })),
        1
    );
    // OBS-014: aynı sonuç agent'ın kendi kaydıyla da doğrulanır — köprü için
    // tek bağlantı açıldı ve hiçbiri kapanmadı.
    assert_eq!(agent_connects_for(&agent, bridge.child.id()), 1);
    assert_eq!(
        agent_outcomes_for(&agent, bridge.child.id()),
        Vec::<String>::new(),
        "agent köprü bağlantısını kapattı"
    );
    assert_eq!(bridge_drop_reasons(&bridge), Vec::<String>::new());

    // 7. Agent yeniden başlar (motor yine kapalı başlar): bağlantı kurulur,
    //    önce UNAVAILABLE görülür, kapı açılınca kullanım verisi tekrar görünür.
    let shown = some_snapshots(&bridge);
    let hidden = none_snapshots(&bridge);
    agent.stop();
    std::fs::remove_file(&gate).unwrap();
    let agent = Agent::start_with(&dir, &gated);
    diag.agent("agent#2", &agent);
    diag.note("agent yeniden başlatıldı".into());
    wait("köprü yeniden bağlanmadı", 60, &|| {
        bridge_events(&bridge, is_connected) >= 2
    });
    wait(
        "yeniden başlatmadan sonra motor kapalıyken anlık görüntü gelmedi",
        30,
        &|| none_snapshots(&bridge) > hidden,
    );
    assert_eq!(some_snapshots(&bridge), shown);
    std::fs::write(&gate, b"go").unwrap();
    wait(
        "agent yeniden başladıktan sonra kullanım süresi gelmedi",
        60,
        &|| some_snapshots(&bridge) > shown,
    );
    assert_eq!(bridge_events(&bridge, is_connected), 2);
    bridge.close();
    agent.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // SAFETY: sinyal 0 yalnız sürecin varlığını sorar.
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

#[cfg(windows)]
fn alive(pid: u32) -> bool {
    let out = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .expect("tasklist");
    String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
}

/// BUG-012: test başarısız olduğunda (panik) başlattığı süreçler geride kalmaz.
#[test]
fn failing_test_does_not_leave_child_processes_behind() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("ks-drop-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pids = Arc::new(Mutex::new((0u32, 0u32)));
    let seen = pids.clone();
    let scratch = dir.clone();
    let result = std::panic::catch_unwind(move || {
        let agent = Agent::start(&scratch);
        let bridge = Bridge::spawn(&scratch);
        *seen.lock().unwrap() = (agent.id(), bridge.child.id());
        assert!(alive(agent.id()) && alive(bridge.child.id()));
        panic!("bilerek: başarısız test benzetimi");
    });
    assert!(result.is_err());
    let (agent_pid, bridge_pid) = *pids.lock().unwrap();
    assert!(agent_pid != 0 && bridge_pid != 0);
    let t = Instant::now();
    while alive(agent_pid) || alive(bridge_pid) {
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "yetim süreç kaldı: agent={} köprü={}",
            alive(agent_pid),
            alive(bridge_pid)
        );
        thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn wait_until(what: &str, secs: u64, done: impl Fn() -> bool) {
    let t = Instant::now();
    while !done() {
        assert!(t.elapsed() < Duration::from_secs(secs), "{what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// OBS-014 kontrollü durum: bağlantıyı **agent** kapatır. Motor hiç başlamazsa
/// köprünün `GET_SCREEN_TIME` istekleri `UNAVAILABLE` alır ve agent beşinci
/// hatada bağlantıyı kapatır (bilinen BUG-012 artığı: hata bütçesi). Tanılama
/// bunu agent'ın kararı olarak sınıflandırmalıdır; köprü zaman aşımı değildir.
#[test]
fn diagnostics_identify_an_agent_side_close() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("ks-diag-a-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("policy.json"), policy_json(1, 120)).unwrap();
    let gate_arg = dir.join("engine.gate").display().to_string();
    let diag = Diag::default();
    // Kapı hiç açılmaz (motor en çok 60 sn sonra kendiliğinden başlar).
    let agent = Agent::start_with(&dir, &["--dev-engine-start-gate", gate_arg.as_str()]);
    let bridge = Bridge::spawn(&dir);
    diag.agent("agent", &agent);
    diag.bridge(&bridge);
    let connected_at = Instant::now();
    wait_until("köprü bağlanmadı", 30, || {
        bridge_events(&bridge, is_connected) >= 1
    });
    wait_until("agent bağlantıyı kapatmadı", 45, || {
        !agent_outcomes_for(&agent, bridge.child.id()).is_empty()
    });
    let outcomes = agent_outcomes_for(&agent, bridge.child.id());
    wait_until("köprü kopmayı bildirmedi", 15, || {
        !bridge_drop_reasons(&bridge).is_empty()
    });
    let reasons = bridge_drop_reasons(&bridge);
    eprintln!(
        "agent kapatması: {} ms sonra; agent sonucu {:?}; köprü nedeni {:?}",
        connected_at.elapsed().as_millis(),
        outcomes,
        reasons
    );
    assert_eq!(outcomes[0], "TooManyErrors");
    assert!(
        !reasons[0].contains("response timeout"),
        "köprü zaman aşımı bildirdi: {reasons:?}"
    );
    assert_eq!(
        classify_disconnect(Some(&outcomes[0]), Some(&reasons[0])),
        "agent_error_budget"
    );
    // Hiçbir aşamada kullanım süresi gösterilmedi (motor kapalıydı).
    assert_eq!(
        bridge_events(
            &bridge,
            |e| matches!(e, BridgeEvent::Snapshot(s) if s.screen_time.is_some())
        ),
        0
    );
    bridge.close();
    agent.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

/// OBS-014 kontrollü durum: bağlantıyı **helper** bırakır. Agent süreci yanıt
/// veremeyecek biçimde dondurulur; köprü yanıt zaman aşımına (3 sn) uğrar ve
/// yeniden bağlanır. Tanılama bunu helper zaman aşımı olarak sınıflandırmalıdır.
#[test]
fn diagnostics_identify_a_helper_side_timeout() {
    let _serial = serial();
    let dir = std::env::temp_dir().join(format!("ks-diag-h-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("policy.json"), policy_json(1, 120)).unwrap();
    let diag = Diag::default();
    let agent = Agent::start(&dir);
    let bridge = Bridge::spawn(&dir);
    diag.agent("agent", &agent);
    diag.bridge(&bridge);
    bridge.wait_screen_time("başlangıç", Duration::from_secs(20), |s| {
        s.policy.source == PolicySource::DevFile
    });
    assert_eq!(bridge_events(&bridge, is_connected), 1);
    assert_eq!(bridge_drop_reasons(&bridge), Vec::<String>::new());

    diag.note("agent donduruluyor".into());
    // Yoklama aralığı (2 sn) + yanıt zaman aşımı (3 sn) + pay.
    agent.freeze_for(Duration::from_secs(7));
    diag.note("agent sürdürüldü".into());
    wait_until("köprü zaman aşımını bildirmedi", 15, || {
        !bridge_drop_reasons(&bridge).is_empty()
    });
    wait_until("köprü yeniden bağlanmadı", 30, || {
        bridge_events(&bridge, is_connected) >= 2
    });
    wait_until("agent kopmayı kaydetmedi", 15, || {
        !agent_outcomes_for(&agent, bridge.child.id()).is_empty()
    });
    let reasons = bridge_drop_reasons(&bridge);
    let outcomes = agent_outcomes_for(&agent, bridge.child.id());
    eprintln!("helper zaman aşımı: köprü nedeni {reasons:?}; agent sonucu {outcomes:?}");
    assert!(
        reasons[0].contains("response timeout"),
        "beklenen neden zaman aşımıydı: {reasons:?}"
    );
    // Agent bu kopmayı kendi kararı olarak kaydetmez (hata bütçesi vb. değil).
    assert!(
        outcomes[0].starts_with("PeerClosed") || outcomes[0].starts_with("Broken"),
        "agent sonucu: {outcomes:?}"
    );
    assert_eq!(
        classify_disconnect(Some(&outcomes[0]), Some(&reasons[0])),
        "helper_response_timeout"
    );
    bridge.close();
    agent.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn diagnostics_parse_and_classify() {
    let line = r#"ts_ms=1 event=client_disconnected pid=42 exe="C:\\a b\\kindora-helper.exe" outcome="Broken(\"frame truncated\")" requests=7 errors=0 duration_ms=12"#;
    assert_eq!(field(line, "pid").as_deref(), Some("42"));
    assert_eq!(
        field(line, "outcome").as_deref(),
        Some("Broken(\"frame truncated\")")
    );
    assert_eq!(field(line, "requests").as_deref(), Some("7"));
    assert_eq!(field(line, "missing"), None);
    let c = classify_disconnect;
    assert_eq!(
        c(Some("TooManyErrors"), Some("connection closed by agent")),
        "agent_error_budget"
    );
    assert_eq!(c(Some("IdleTimeout"), None), "agent_idle_timeout");
    assert_eq!(
        c(Some("MessageTooLarge"), Some("protocol: x")),
        "agent_frame_desync"
    );
    assert_eq!(
        c(Some("PeerClosed"), Some("response timeout")),
        "helper_response_timeout"
    );
    assert_eq!(
        c(Some("PeerClosed"), Some("protocol: mismatch")),
        "helper_protocol_error"
    );
    assert_eq!(
        c(Some("Broken(\"x\")"), Some("io: y")),
        "agent_broken_stream"
    );
    assert_eq!(
        c(None, Some("connection closed by agent")),
        "agent_closed_no_record"
    );
    assert_eq!(c(None, None), "unknown");
}
