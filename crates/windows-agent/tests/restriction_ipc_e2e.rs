//! P1.E.5B — salt okunur `GET_RESTRICTION`: gerçek `kindora-agent` (console)
//! ve `kindora-helper` süreçleriyle uçtan uca (ADR-0016 §17).
//!
//! Sınanan: köprü anlık görüntüsünün kısıtlama durumunu taşıması; bayraksız
//! agent `DISABLED`, bayraklı agent `FREE`; motor hazır değilken `UNAVAILABLE`
//! ve aynı bağlantıda düzelme; agent yeniden başlayınca yeniden bağlanma ve
//! yeni dönem; köprü kapanınca agent'ın ve ölçümün sürmesi.
//!
//! DOĞRULAMAZ: `RESTRICTED` (güvenli DEV dosyası Windows ACL'i ister — agent
//! çalışma zamanı testlerinde benzetimle, `ci/p1e5b-restriction-ipc.ps1` ile
//! gerçek LocalService servisinde sınanır), yetkisiz helper (çekirdek
//! testlerinde ve CI betiğinde). Hiçbir test ekran üretmez.

use ipc_protocol::bridge::{decode_bridge_event, BridgeEvent, LinkState};
use ipc_protocol::{decode_response, Payload, RestrictionState, RestrictionStatus};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Windows'ta bütün agent'lar aynı adlandırılmış boruyu kullanır: testler sırayla.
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

/// Test başarısız olsa bile alt süreci sonlandırır ve sınırlı süre bekler.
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

struct Agent(Child);

impl Drop for Agent {
    fn drop(&mut self) {
        reap(&mut self.0);
    }
}

impl Agent {
    fn start(dir: &Path, extra: &[&str]) -> Agent {
        let mut args = vec!["console".to_string()];
        args.extend(extra.iter().map(|s| s.to_string()));
        args.extend(transport_args(dir));
        args.extend(["--data-dir".into(), dir.join("data").display().to_string()]);
        let child = Command::new(agent_bin())
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("agent spawn");
        Agent(child)
    }

    fn stop(mut self) {
        #[cfg(unix)]
        {
            // SAFETY: kendi alt sürecimize sinyal; SIGINT → düzgün kapanış.
            unsafe { libc::kill(self.0.id() as i32, libc::SIGINT) };
        }
        #[cfg(windows)]
        {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }

    fn alive(&mut self) -> bool {
        self.0.try_wait().ok().flatten().is_none()
    }
}

struct Bridge {
    child: Child,
    stdin: Option<ChildStdin>,
    events: Arc<Mutex<Vec<BridgeEvent>>>,
}

impl Drop for Bridge {
    fn drop(&mut self) {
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
            .stderr(Stdio::null())
            .spawn()
            .expect("bridge spawn");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                sink.lock()
                    .unwrap()
                    .push(decode_bridge_event(&line).expect("valid event"));
            }
        });
        Bridge {
            child,
            stdin,
            events,
        }
    }

    fn count(&self, pred: impl Fn(&BridgeEvent) -> bool) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| pred(e))
            .count()
    }

    fn links(&self, state: LinkState) -> usize {
        self.count(|e| matches!(e, BridgeEvent::Link { state: s, .. } if *s == state))
    }

    /// `from` indeksinden sonraki ilk uygun kısıtlama durumunu bekler.
    fn wait_restriction(
        &self,
        what: &str,
        from: usize,
        pred: impl Fn(&RestrictionStatus) -> bool,
    ) -> RestrictionStatus {
        let t = Instant::now();
        loop {
            let found = self
                .events
                .lock()
                .unwrap()
                .iter()
                .skip(from)
                .find_map(|e| match e {
                    BridgeEvent::Snapshot(s) => s.restriction.clone().filter(|r| pred(r)),
                    _ => None,
                });
            if let Some(r) = found {
                assert_eq!(r.validate(), Ok(()), "{r:?}");
                return r;
            }
            assert!(
                t.elapsed() < Duration::from_secs(60),
                "{what}: beklenen durum gelmedi; olaylar: {:#?}",
                self.events
                    .lock()
                    .unwrap()
                    .iter()
                    .rev()
                    .take(3)
                    .collect::<Vec<_>>()
            );
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn len(&self) -> usize {
        self.events.lock().unwrap().len()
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

/// `kindora-helper <cmd>` tek seferlik; yanıt gelene kadar (sınırlı) yineler.
fn one_shot(dir: &Path, cmd: &str) -> Payload {
    let mut args = vec![cmd.to_string()];
    args.extend(transport_args(dir));
    let t = Instant::now();
    loop {
        let out = Command::new(helper_bin())
            .args(&args)
            .output()
            .expect("helper");
        if out.status.success() {
            return decode_response(&out.stdout)
                .expect("json yanıt")
                .payload
                .expect("yük");
        }
        assert!(t.elapsed() < Duration::from_secs(15), "agent yanıt vermedi");
        thread::sleep(Duration::from_millis(200));
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("ke5b-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn bridge_reads_disabled_then_free_across_agent_restarts_and_never_writes() {
    let _serial = serial();
    let dir = temp_dir("states");

    // 1. Bayraksız agent (P1.D davranışı): DISABLED; kullanım süresi etkilenmez.
    let agent = Agent::start(&dir, &[]);
    let bridge = Bridge::spawn(&dir);
    let s = bridge.wait_restriction("bayraksız agent", 0, |r| {
        r.state != RestrictionState::Unavailable
    });
    assert_eq!(s.state, RestrictionState::Disabled);
    assert_eq!(s.detail.as_deref(), Some("not_enabled"));
    assert_eq!(s.active, None);
    assert!(
        bridge.count(|e| matches!(e, BridgeEvent::Snapshot(s) if s.screen_time.is_some())) >= 1,
        "kullanım süresi anlık görüntüde kalmalı"
    );
    // Tek seferlik sorgu aynı durumu verir.
    match one_shot(&dir, "restriction") {
        Payload::Restriction(r) => assert_eq!(r.state, RestrictionState::Disabled),
        other => panic!("beklenmeyen yanıt: {other:?}"),
    }
    assert_eq!(bridge.links(LinkState::Connected), 1);

    // 2. Agent durdu: bağlantı yok. Köprü son durumu "güncel" diye yinelemez
    //    (bağlantı yokken anlık görüntü gönderilmez).
    agent.stop();
    let t = Instant::now();
    while bridge.links(LinkState::Disconnected) == 0 {
        assert!(t.elapsed() < Duration::from_secs(30), "kopma algılanmadı");
        thread::sleep(Duration::from_millis(50));
    }
    let after_stop = bridge.len();
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        bridge
            .events
            .lock()
            .unwrap()
            .iter()
            .skip(after_stop)
            .filter(|e| matches!(e, BridgeEvent::Snapshot(_)))
            .count(),
        0,
        "agent yokken anlık görüntü gönderildi"
    );

    // 3. Özellik açık agent: yeniden bağlanma, FREE, dönem etiketi.
    let flags = ["--dev-restriction", "--dev-restriction-migrate"];
    let agent = Agent::start(&dir, &flags);
    let from = bridge.len();
    let free = bridge.wait_restriction("özellik açık", from, |r| {
        r.state != RestrictionState::Unavailable
    });
    assert_eq!(free.state, RestrictionState::Free, "{free:?}");
    assert_eq!(free.active, None);
    let first_epoch = free.agent_epoch.clone().expect("dönem etiketi");
    assert!(bridge.links(LinkState::Connected) >= 2);

    // 4. Agent yeniden başlatıldı: yeni dönem, yine FREE.
    agent.stop();
    let mut agent = Agent::start(&dir, &flags);
    let from = bridge.len();
    let again = bridge.wait_restriction("yeniden başlatma", from, |r| {
        r.state == RestrictionState::Free && r.agent_epoch.as_deref() != Some(&first_epoch)
    });
    assert_eq!(again.active, None);
    assert!(bridge.links(LinkState::Connected) >= 3);

    // 5. Köprü kapanır: agent ve kullanım süresi ölçümü sürer; durum aynı.
    bridge.close();
    thread::sleep(Duration::from_millis(500));
    assert!(agent.alive(), "köprü kapanınca agent kapanmamalı");
    assert!(matches!(
        one_shot(&dir, "screen-time"),
        Payload::ScreenTime(_)
    ));
    match one_shot(&dir, "restriction") {
        Payload::Restriction(r) => {
            assert_eq!(r.state, RestrictionState::Free);
            assert_eq!(r.agent_epoch, again.agent_epoch);
        }
        other => panic!("beklenmeyen yanıt: {other:?}"),
    }
    agent.stop();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn not_ready_agent_is_unavailable_and_recovers_on_the_same_connection() {
    let _serial = serial();
    let dir = temp_dir("gate");
    let gate = dir.join("engine.gate");
    let gate_arg = gate.display().to_string();
    let agent = Agent::start(&dir, &["--dev-engine-start-gate", gate_arg.as_str()]);
    let bridge = Bridge::spawn(&dir);

    // Motor başlamadı: UNAVAILABLE (DISABLED, FREE veya UNSUPPORTED değil).
    let unavailable = |b: &Bridge| {
        b.count(|e| {
            matches!(e, BridgeEvent::Snapshot(s)
                if s.restriction.as_ref().is_some_and(|r| r.state == RestrictionState::Unavailable
                    && r.detail.as_deref() == Some("engine_not_ready")))
        })
    };
    // Varsayılan hata bütçesi 5'tir; 8 döngü boyunca bağlantı kopmamalı:
    // GET_RESTRICTION "hazır değil" yanıtı bütçeyi tüketmez.
    let t = Instant::now();
    while unavailable(&bridge) < 8 {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "UNAVAILABLE anlık görüntüleri gelmedi"
        );
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        bridge.count(|e| matches!(e, BridgeEvent::Snapshot(s)
            if s.restriction.as_ref().is_some_and(|r| r.state != RestrictionState::Unavailable))),
        0
    );
    std::fs::write(&gate, b"go").unwrap();
    let from = bridge.len();
    let s = bridge.wait_restriction("motor başladıktan sonra", from, |r| {
        r.state != RestrictionState::Unavailable
    });
    assert_eq!(s.state, RestrictionState::Disabled);
    // Kullanım süresi de aynı köprüde geri gelir (BUG-012 yinelenmedi).
    let t = Instant::now();
    while bridge.count(|e| matches!(e, BridgeEvent::Snapshot(s) if s.screen_time.is_some())) == 0 {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "kullanım süresi gelmedi"
        );
        thread::sleep(Duration::from_millis(50));
    }
    bridge.close();
    agent.stop();
    let _ = std::fs::remove_dir_all(&dir);
}
