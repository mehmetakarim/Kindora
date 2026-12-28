//! Durum makinesi, imzaları gerçekten doğrulayan bellek içi bir sunucuya karşı.

use device_cloud::machine::{CloudConfig, CloudMachine, KEY_NOT_FOUND};
use device_cloud::protocol::{b64, check_number, signing_text, thumbprint, Action};
use device_cloud::store::{CloudStore, CLOUD_DB_FILE_NAME};
use device_cloud::{HttpReply, KeyError, KeyStore, Offline, Transport};
use ipc_protocol::PairingPhase;
use p256::ecdsa::signature::{Signer, Verifier};
use p256::ecdsa::{Signature, SigningKey, VerifyingKey};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const DEVICE: &str = "0b7e1a52-3c1d-4f5e-8a9b-0c1d2e3f4a5b";
const PAIRING: &str = "1b7e1a52-3c1d-4f5e-8a9b-0c1d2e3f4a5b";
const WALL: u64 = 1_798_000_000_000;

static COUNTER: AtomicU64 = AtomicU64::new(1);
fn random() -> Option<[u8; 16]> {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let mut b = [7u8; 16];
    b[..8].copy_from_slice(&n.to_le_bytes());
    Some(b)
}

#[derive(Clone, Default)]
struct Keys(Arc<Mutex<HashMap<String, SigningKey>>>);
impl Keys {
    fn get(&self, n: &str) -> Result<SigningKey, KeyError> {
        let map = self.0.lock().unwrap();
        map.get(n).cloned().ok_or(KeyError(KEY_NOT_FOUND))
    }
    fn count(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}
fn public(k: &SigningKey) -> [u8; 65] {
    let p = k.verifying_key().to_sec1_point(false);
    p.as_bytes().try_into().unwrap()
}
impl KeyStore for Keys {
    fn create(&self, name: &str) -> Result<([u8; 65], String), KeyError> {
        let name = format!("store:{name}");
        let mut raw = [1u8; 32];
        raw[..16].copy_from_slice(&random().unwrap());
        let k = SigningKey::from_slice(&raw).unwrap();
        self.0.lock().unwrap().insert(name.clone(), k.clone());
        Ok((public(&k), name))
    }
    fn public_key(&self, name: &str) -> Result<[u8; 65], KeyError> {
        self.get(name).map(|k| public(&k))
    }
    fn sign(&self, name: &str, m: &[u8]) -> Result<[u8; 64], KeyError> {
        let s: Signature = self.get(name)?.sign(m);
        Ok(s.to_bytes().into())
    }
    fn delete(&self, name: &str) -> Result<(), KeyError> {
        self.0.lock().unwrap().remove(name);
        Ok(())
    }
}

#[derive(Default)]
struct Cloud {
    offline: bool,
    clock_ms: u64,
    key: Option<[u8; 65]>,
    status: &'static str,
    revoked: bool,
    policy: u32,
    nonces: HashSet<String>,
    seen: Vec<String>,
    /// Sonraki yanıt yerine döner.
    forced: Option<(u16, &'static str)>,
}
#[derive(Clone)]
struct Net(Arc<Mutex<Cloud>>);

impl Transport for Net {
    fn post(
        &self,
        action: &str,
        h: &[(&'static str, String)],
        body: &[u8],
    ) -> Result<HttpReply, Offline> {
        let mut c = self.0.lock().unwrap();
        c.seen.push(action.into());
        if c.offline {
            return Err(Offline);
        }
        let reply = |status: u16, v: Value| {
            Ok(HttpReply {
                status,
                body: v.to_string().into_bytes(),
            })
        };
        if let Some((status, text)) = c.forced.take() {
            return Ok(HttpReply {
                status,
                body: text.into(),
            });
        }
        let get = |n: &str| h.iter().find(|(k, _)| *k == n).unwrap().1.clone();
        let at: u64 = get("x-kindora-timestamp").parse().unwrap();
        if at.abs_diff(c.clock_ms) > 300_000 {
            return reply(
                401,
                json!({"ok": false, "error": "stale_timestamp", "server_time_ms": c.clock_ms}),
            );
        }
        let raw_body = body;
        let body: Value = serde_json::from_slice(raw_body).unwrap();
        let act = [
            Action::PairingStart,
            Action::PairingStatus,
            Action::PairingCancel,
            Action::Sync,
        ]
        .into_iter()
        .find(|a| a.as_str() == action)
        .unwrap();
        if act == Action::PairingStart {
            use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
            let raw = URL_SAFE_NO_PAD
                .decode(body["public_key"].as_str().unwrap())
                .unwrap();
            c.key = Some(raw.try_into().unwrap());
            c.status = "pending";
        }
        let key = c.key.unwrap();
        assert_eq!(get("x-kindora-key"), thumbprint(&key));
        let text = signing_text(
            act,
            &thumbprint(&key),
            at,
            &get("x-kindora-nonce"),
            raw_body,
        );
        let sig = {
            use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
            Signature::from_slice(&URL_SAFE_NO_PAD.decode(get("x-kindora-signature")).unwrap())
                .unwrap()
        };
        let verified = VerifyingKey::from_sec1_bytes(&key)
            .unwrap()
            .verify(text.as_bytes(), &sig)
            .is_ok();
        assert!(verified, "imza geçersiz: {action}");
        assert!(c.nonces.insert(get("x-kindora-nonce")), "nonce yinelendi");
        match act {
            Action::PairingStart => reply(
                200,
                json!({"ok": true, "pairing_id": PAIRING, "code": "ABCD2345", "expires_in_secs": 600}),
            ),
            Action::PairingStatus => reply(
                200,
                json!({"ok": true, "status": c.status, "device_id": DEVICE,
                "device_name": "Oda PC", "family_name": "Aile", "child_name": "Çocuk"}),
            ),
            Action::PairingCancel => {
                c.status = "cancelled";
                reply(200, json!({"ok": true}))
            }
            Action::Sync if c.revoked => {
                reply(403, json!({"ok": false, "error": "device_revoked"}))
            }
            Action::Sync => reply(
                200,
                json!({"ok": true, "device_id": DEVICE, "device_name": "Oda PC", "policy_version": c.policy}),
            ),
        }
    }
}

struct Lab {
    dir: PathBuf,
    keys: Keys,
    cloud: Arc<Mutex<Cloud>>,
    m: CloudMachine,
    mono: u64,
}

fn machine(dir: &Path, keys: &Keys, cloud: &Arc<Mutex<Cloud>>, server: &str) -> CloudMachine {
    let cfg = CloudConfig {
        server: server.into(),
        platform: "dev",
        agent_version: "0.1.0".into(),
        device_name: "PC".into(),
    };
    CloudMachine::new(
        cfg,
        CloudStore::open(dir).unwrap(),
        Box::new(keys.clone()),
        Box::new(Net(cloud.clone())),
        random,
    )
    .unwrap()
}

impl Lab {
    fn new() -> Lab {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("kindora-cloud-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let keys = Keys::default();
        let cloud = Arc::new(Mutex::new(Cloud {
            clock_ms: WALL,
            ..Cloud::default()
        }));
        let m = machine(&dir, &keys, &cloud, "https://a.test");
        Lab {
            dir,
            keys,
            cloud,
            m,
            mono: 0,
        }
    }
    fn restart(&mut self, server: &str) {
        self.m = machine(&self.dir, &self.keys, &self.cloud, server);
        self.mono = 0;
    }
    /// `secs` saniye boyunca saniyede bir adım.
    fn run(&mut self, secs: u64) {
        for _ in 0..secs {
            self.mono += 1000;
            self.m.tick(WALL + self.mono, self.mono);
        }
    }
    fn set(&self, f: impl FnOnce(&mut Cloud)) {
        f(&mut self.cloud.lock().unwrap());
    }
    fn calls(&self) -> usize {
        self.cloud.lock().unwrap().seen.len()
    }
    fn status(&self) -> ipc_protocol::PairingStatus {
        let s = self.m.status(WALL + self.mono);
        assert_eq!(s.validate(), Ok(()));
        s
    }
    fn pair(&mut self) {
        self.mono += 10_000;
        assert_eq!(self.m.request_start(self.mono), "accepted");
        self.run(1);
        self.set(|c| c.status = "approved");
        self.run(5);
        assert_eq!(self.status().phase, PairingPhase::Paired);
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn an_unpaired_device_sends_nothing() {
    let mut l = Lab::new();
    l.run(600);
    assert_eq!(l.calls(), 0);
    assert_eq!(l.status().phase, PairingPhase::Unpaired);
    assert_eq!(l.keys.count(), 0);
}

#[test]
fn pairing_runs_from_code_to_first_sync() {
    let mut l = Lab::new();
    assert_eq!(l.m.request_start(0), "accepted");
    assert_eq!(l.m.request_start(1), "throttled");
    assert_eq!(l.status().phase, PairingPhase::Starting);
    l.run(1);
    let s = l.status();
    assert_eq!(s.phase, PairingPhase::Pending);
    assert_eq!(s.code.as_deref(), Some("ABCD2345"));
    let key = l.cloud.lock().unwrap().key.unwrap();
    assert_eq!(s.check_number, Some(check_number(&key)));
    // Kod diske yazılmaz.
    for f in std::fs::read_dir(&l.dir).unwrap() {
        let bytes = std::fs::read(f.unwrap().path()).unwrap();
        assert!(!bytes.windows(8).any(|w| w == b"ABCD2345"));
    }
    l.set(|c| c.status = "claimed");
    l.run(3);
    let s = l.status();
    assert_eq!((s.phase, s.code), (PairingPhase::Claimed, None));
    l.set(|c| {
        c.status = "approved";
        c.policy = 4;
    });
    l.run(5);
    let s = l.status();
    assert_eq!(s.phase, PairingPhase::Paired);
    assert_eq!(s.family_name.as_deref(), Some("Aile"));
    assert!(s.last_sync_ms.is_some());
    assert_eq!(l.m.request_start(1_000_000), "already_paired");
    assert_eq!(l.m.request_cancel(WALL), "not_pending");
    // Atanan politika yalnız kaydedilir.
    let ev = l.m.take_events();
    assert!(ev.iter().any(|e| e.detail == "version=4 applied=false"));
    // Olaylarda kod, ad, kimlik yok.
    let text = format!("{ev:?}");
    for secret in [
        "ABCD2345",
        "Aile",
        "Çocuk",
        "Oda PC",
        DEVICE,
        PAIRING,
        &b64(&key),
    ] {
        assert!(!text.contains(secret), "{secret}");
    }
    // Kimlik yeniden başlatmada korunur.
    l.restart("https://a.test");
    assert_eq!(l.status().phase, PairingPhase::Paired);
}

#[test]
fn closed_pairings_drop_their_key() {
    for (server, local) in [
        ("rejected", "rejected"),
        ("expired", "expired"),
        ("cancelled", "cancelled"),
    ] {
        let mut l = Lab::new();
        l.m.request_start(0);
        l.run(1);
        assert_eq!(l.keys.count(), 1);
        l.set(|c| c.status = server);
        l.run(4);
        let s = l.status();
        assert_eq!(s.phase, PairingPhase::Unpaired);
        assert_eq!(s.last_result.as_deref(), Some(local));
        assert_eq!(l.keys.count(), 0);
    }
    let mut l = Lab::new();
    l.m.request_start(0);
    l.run(1);
    assert_eq!(l.m.request_cancel(WALL + l.mono), "accepted");
    assert_eq!(l.cloud.lock().unwrap().status, "cancelled");
    assert_eq!(l.keys.count(), 0);
}

#[test]
fn a_new_code_uses_a_new_key() {
    let mut l = Lab::new();
    l.m.request_start(0);
    l.run(1);
    let first = l.cloud.lock().unwrap().key;
    l.run(10);
    assert_eq!(l.m.request_start(l.mono), "accepted");
    l.run(1);
    assert_ne!(l.cloud.lock().unwrap().key, first);
    assert_eq!(l.keys.count(), 1);
}

#[test]
fn outages_and_odd_replies_never_unpair() {
    let mut l = Lab::new();
    l.pair();
    l.set(|c| c.offline = true);
    let before = l.calls();
    l.run(4 * 3600);
    let tries = l.calls() - before;
    assert!((10..40).contains(&tries), "geri çekilme: {tries}");
    let s = l.status();
    assert_eq!(
        (s.phase, s.detail.as_deref()),
        (PairingPhase::Paired, Some("offline"))
    );
    l.set(|c| c.offline = false);
    l.run(901);
    assert_eq!(l.status().detail, None);
    for forced in [
        (500, r#"{"ok":false,"error":"device_revoked"}"#),
        (403, "<html>captive portal</html>"),
        (401, r#"{"ok":false,"error":"unknown_device"}"#),
        (
            200,
            r#"{"ok":true,"device_id":"9b7e1a52-3c1d-4f5e-8a9b-0c1d2e3f4a5b","device_name":"x","policy_version":0}"#,
        ),
        (302, ""),
    ] {
        l.set(|c| c.forced = Some(forced));
        l.run(301);
        assert_eq!(l.status().phase, PairingPhase::Paired, "{forced:?}");
        l.run(60);
    }
}

#[test]
fn revocation_unpairs_and_allows_a_new_family() {
    let mut l = Lab::new();
    l.pair();
    let old = l.cloud.lock().unwrap().key;
    l.set(|c| c.revoked = true);
    l.run(301);
    let s = l.status();
    assert_eq!(s.phase, PairingPhase::Unpaired);
    assert_eq!(s.last_result.as_deref(), Some("revoked"));
    assert_eq!(s.family_name, None);
    assert_eq!(l.keys.count(), 0);
    let calls = l.calls();
    l.run(3600);
    assert_eq!(l.calls(), calls, "iptalden sonra ağ yok");
    l.set(|c| c.revoked = false);
    l.pair();
    assert_ne!(l.cloud.lock().unwrap().key, old);
}

#[test]
fn a_pending_pairing_survives_restart_without_its_code() {
    let mut l = Lab::new();
    l.m.request_start(0);
    l.run(1);
    l.restart("https://a.test");
    let s = l.status();
    assert_eq!((s.phase, s.code), (PairingPhase::Pending, None));
    assert!(s.check_number.is_some());
    l.set(|c| c.status = "approved");
    l.run(3);
    assert_eq!(l.status().phase, PairingPhase::Paired);
}

#[test]
fn a_wrong_clock_is_corrected_only_for_signing() {
    let mut l = Lab::new();
    l.set(|c| c.clock_ms = WALL + 86_400_000);
    l.pair();
    // İmza zamanı düzeltildi; yerel zaman değişmedi.
    assert!(l.status().last_sync_ms.unwrap() < WALL + 60_000);
}

#[test]
fn identity_is_not_sent_to_another_server() {
    let mut l = Lab::new();
    l.pair();
    l.restart("https://b.test");
    let calls = l.calls();
    l.run(600);
    assert_eq!(l.calls(), calls);
    let s = l.status();
    assert_eq!(
        (s.phase, s.detail.as_deref()),
        (PairingPhase::Paired, Some("server_changed"))
    );
}

#[test]
fn a_lost_key_ends_the_pairing_and_a_corrupt_store_is_kept() {
    let mut l = Lab::new();
    l.pair();
    l.keys.0.lock().unwrap().clear();
    l.run(301);
    assert_eq!(l.status().last_result.as_deref(), Some("key_lost"));

    let l = Lab::new();
    let other = l.dir.join("corrupt");
    std::fs::create_dir_all(&other).unwrap();
    let db = other.join(CLOUD_DB_FILE_NAME);
    let junk = vec![b'x'; 8192];
    std::fs::write(&db, &junk).unwrap();
    assert!(CloudStore::open(&other).is_err());
    assert_eq!(std::fs::read(&db).unwrap(), junk, "bozuk dosya silinmez");
}
