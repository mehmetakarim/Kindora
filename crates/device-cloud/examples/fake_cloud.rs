//! CI için geri döngü sunucusu (127.0.0.1). ÜRETİM SUNUCUSU DEĞİLDİR: yalnız
//! Windows agent'ının gerçek anahtarla attığı imzaları doğrular ve eşleştirme
//! adımlarını betiğin istediği sırayla döndürür. Gerçek sunucu davranışı
//! (Auth, RLS, onay) `supabase/tests` altında gerçek Supabase'e karşı sınanır.
//!
//! P2.C: `claimed` durumunda yalnız `approval_key` ile eşleşen cihaz onayı kabul
//! edilir; `approved` cihaz onayı yoksa verilmez (gerçek sunucudaki kural).
//!
//! `POST /test/set {"status":…,"revoked":…,"down":…,"approval_key":…,"recovery":…}` ve `GET /test/state`
//! yalnız CI betiği içindir.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use device_cloud::protocol::{signing_text, thumbprint, Action};
use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DEVICE: &str = "0b7e1a52-3c1d-4f5e-8a9b-0c1d2e3f4a5b";
const PAIRING: &str = "1b7e1a52-3c1d-4f5e-8a9b-0c1d2e3f4a5b";

struct Server {
    key: Option<[u8; 65]>,
    nonces: HashSet<String>,
    status: String,
    revoked: bool,
    down: bool,
    requests: u32,
    syncs: u32,
    starts: u32,
    refused: Vec<&'static str>,
    approval_key: String,
    locally_approved: bool,
    /// Cihazın bildirdiği hesap türü.
    account: String,
    wrong_approvals: u32,
    recovery: String,
    recoveries: u32,
}

struct Request {
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn read_request(s: &TcpStream) -> Option<Request> {
    let mut r = BufReader::new(s);
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    let path = line.split(' ').nth(1)?.to_owned();
    let mut headers = vec![];
    loop {
        let mut h = String::new();
        r.read_line(&mut h).ok()?;
        let Some((k, v)) = h.trim_end().split_once(':') else {
            break;
        };
        headers.push((k.to_ascii_lowercase(), v.trim().to_owned()));
    }
    let len = headers
        .iter()
        .find(|(k, _)| k == "content-length")
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0; len.min(8192)];
    r.read_exact(&mut body).ok()?;
    Some(Request {
        path,
        headers,
        body,
    })
}

impl Server {
    /// İmza, zaman ve nonce doğruysa eylemi döndürür.
    fn verify(&mut self, r: &Request) -> Result<Action, &'static str> {
        let name = r.path.rsplit('/').next().unwrap_or("");
        let action = Action::from_name(name).ok_or("unknown_action")?;
        let get = |n: &str| {
            let h = r.headers.iter().find(|(k, _)| k == n);
            h.map(|(_, v)| v.clone()).ok_or("missing_header")
        };
        let body: Value = serde_json::from_slice(&r.body).map_err(|_| "bad_body")?;
        let key: [u8; 65] = if action == Action::PairingStart {
            let raw = body["public_key"].as_str().unwrap_or("");
            let raw = URL_SAFE_NO_PAD.decode(raw).map_err(|_| "bad_key")?;
            raw.try_into().map_err(|_| "bad_key")?
        } else {
            self.key.ok_or("no_key")?
        };
        let at: u64 = get("x-kindora-timestamp")?
            .parse()
            .map_err(|_| "bad_time")?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "clock")?;
        if at.abs_diff(now.as_millis() as u64) > 300_000 {
            return Err("stale");
        }
        if get("x-kindora-key")? != thumbprint(&key) {
            return Err("wrong_key");
        }
        let nonce = get("x-kindora-nonce")?;
        let text = signing_text(action, &thumbprint(&key), at, &nonce, &r.body);
        let sig = URL_SAFE_NO_PAD
            .decode(get("x-kindora-signature")?)
            .map_err(|_| "bad_signature")?;
        let sig = Signature::from_slice(&sig).map_err(|_| "bad_signature")?;
        VerifyingKey::from_sec1_bytes(&key)
            .and_then(|k| k.verify(text.as_bytes(), &sig))
            .map_err(|_| "bad_signature")?;
        if !self.nonces.insert(nonce) {
            return Err("replayed");
        }
        self.key = Some(key);
        Ok(action)
    }

    fn device(&mut self, r: &Request) -> (u16, Value) {
        let action = match self.verify(r) {
            Ok(a) => a,
            Err(e) => {
                self.refused.push(e);
                return (401, json!({"ok": false, "error": e}));
            }
        };
        match action {
            Action::PairingStart => {
                self.starts += 1;
                self.status = "pending".into();
                self.revoked = false;
                self.locally_approved = false;
                self.recovery = String::new();
                (
                    200,
                    json!({"ok": true, "pairing_id": PAIRING, "code": "CDEF2345", "expires_in_secs": 600}),
                )
            }
            Action::PairingStatus => (
                200,
                json!({"ok": true, "status": self.status, "device_id": DEVICE,
                    "owner_hint": "t***t@example.test", "locally_approved": self.locally_approved,
                    "expires_in_secs": 900,
                    "device_name": "KdTestPc", "family_name": "KdTestFamily", "child_name": "KdTestChild"}),
            ),
            Action::PairingCancel => {
                self.status = "cancelled".into();
                (200, json!({"ok": true}))
            }
            Action::LocalApproval => {
                let body: Value = serde_json::from_slice(&r.body).unwrap_or_default();
                self.account = body["account_kind"].as_str().unwrap_or("").into();
                let open = if body["subject"] == "pairing" {
                    self.status == "claimed"
                } else {
                    self.recovery == "claimed"
                };
                if !open {
                    return (409, json!({"ok": false, "error": "pairing_closed"}));
                }
                if self.approval_key.is_empty()
                    || body["approval_key"] != self.approval_key.as_str()
                {
                    self.wrong_approvals += 1;
                    return (403, json!({"ok": false, "error": "wrong_approval"}));
                }
                if body["subject"] == "pairing" {
                    self.locally_approved = true;
                } else {
                    self.recovery = "reviewing".into();
                }
                (200, json!({"ok": true}))
            }
            Action::RecoveryStart => {
                self.recoveries += 1;
                self.recovery = "pending".into();
                (
                    200,
                    json!({"ok": true, "recovery_id": PAIRING, "code": "RECV2345", "expires_in_secs": 600}),
                )
            }
            Action::RecoveryStatus => (
                200,
                json!({"ok": true, "status": self.recovery, "owner_hint": "t***t@example.test",
                    "expires_in_secs": 900}),
            ),
            Action::Sync if self.revoked => (403, json!({"ok": false, "error": "device_revoked"})),
            Action::Sync => {
                self.syncs += 1;
                (
                    200,
                    json!({"ok": true, "device_id": DEVICE, "device_name": "KdTestPc", "policy_version": 3}),
                )
            }
        }
    }

    /// `None`: bağlantı yanıtsız kapanır (kesinti).
    fn handle(&mut self, r: &Request) -> Option<(u16, Value)> {
        match r.path.as_str() {
            "/test/set" => {
                let v: Value = serde_json::from_slice(&r.body).ok()?;
                if let Some(s) = v["approval_key"].as_str() {
                    self.approval_key = s.into();
                }
                if let Some(s) = v["recovery"].as_str() {
                    self.recovery = s.into();
                    self.revoked |= s == "released";
                }
                if let Some(s) = v["status"].as_str() {
                    if s == "approved" && !self.locally_approved {
                        return Some((
                            409,
                            json!({"ok": false, "error": "local_approval_required"}),
                        ));
                    }
                    self.status = s.into();
                }
                self.revoked = v["revoked"].as_bool().unwrap_or(self.revoked);
                self.down = v["down"].as_bool().unwrap_or(self.down);
                Some((200, json!({"ok": true})))
            }
            "/test/state" => Some((
                200,
                json!({"requests": self.requests, "starts": self.starts, "syncs": self.syncs,
                    "status": self.status, "refused": self.refused,
                    "locally_approved": self.locally_approved, "account": self.account,
                    "wrong_approvals": self.wrong_approvals, "recovery": self.recovery,
                    "recoveries": self.recoveries,
                    "key": self.key.map(|k| thumbprint(&k))}),
            )),
            _ => {
                self.requests += 1;
                (!self.down).then(|| self.device(r))
            }
        }
    }
}

fn main() -> std::io::Result<()> {
    let port = std::env::args().nth(1).unwrap_or_else(|| "54329".into());
    let listener = TcpListener::bind(format!("127.0.0.1:{port}"))?;
    println!("fake_cloud listening on 127.0.0.1:{port} (CI only)");
    let mut server = Server {
        key: None,
        nonces: HashSet::new(),
        status: String::new(),
        revoked: false,
        down: false,
        requests: 0,
        syncs: 0,
        starts: 0,
        refused: vec![],
        approval_key: String::new(),
        locally_approved: false,
        account: String::new(),
        wrong_approvals: 0,
        recovery: String::new(),
        recoveries: 0,
    };
    for stream in listener.incoming() {
        let Ok(mut s) = stream else { continue };
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let Some(r) = read_request(&s) else { continue };
        if let Some((status, body)) = server.handle(&r) {
            let body = body.to_string();
            let _ = write!(
                s,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    }
    Ok(())
}
