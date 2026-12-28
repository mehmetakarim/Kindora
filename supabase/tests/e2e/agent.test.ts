// GERÇEK agent ve helper ikilileri ↔ yerel Supabase. Agent, bağlantısı
// kesilebilen küçük bir vekil üzerinden konuşur.
// Önce: cargo build -p windows-agent -p windows-session
import assert from "node:assert/strict";
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { call, newFamily, newParent, sleep, stack } from "./lib.ts";

const bin = (n: string) => fileURLToPath(new URL(`../../../target/debug/${n}`, import.meta.url));
const dir = mkdtempSync(join(tmpdir(), "kd-"));
const socket = join(dir, "a.sock");
const data = join(dir, "data");
const config = join(dir, "cloud.json");
const approvalFile = join(dir, "kindora-ownership-approval.json");

/** Ebeveyn panelinin cihazda yazdığı dosyanın eşi. */
function approveHere(subject: string, check: unknown, key: unknown) {
  writeFileSync(
    approvalFile,
    JSON.stringify({
      kind: "kindora-ownership-approval",
      format_version: 1,
      subject,
      check_number: check,
      approval_key: key,
    }),
  );
}

let online = true;
let proxied = 0;
const proxy = createServer((req, res) => {
  if (!online) return void req.socket.destroy();
  proxied++;
  const parts: Buffer[] = [];
  req.on("data", (c: Buffer) => parts.push(c));
  req.on("end", () => {
    const headers = Object.fromEntries(
      Object.entries(req.headers).filter(([k]) => k.startsWith("x-kindora") || k === "content-type"),
    ) as Record<string, string>;
    fetch(stack.url + (req.url ?? ""), { method: "POST", headers, body: Buffer.concat(parts) })
      .then(async (r) => {
        res.writeHead(r.status, { "content-type": "application/json" });
        res.end(await r.text());
      })
      .catch(() => res.destroy());
  });
});

let agent: ChildProcess | undefined;
let log = "";
type Status = Record<string, unknown> & { phase: string };

function helper(command: string): Status | null {
  try {
    const out = execFileSync(bin("kindora-helper"), [command, "--socket", socket], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    });
    const p = (JSON.parse(out) as { payload: Status }).payload;
    return p;
  } catch {
    return null;
  }
}
async function until(what: string, ok: (s: Status) => boolean, ms = 20_000): Promise<Status> {
  let last: Status | null = null;
  for (const end = Date.now() + ms; Date.now() < end; await sleep(150)) {
    last = helper("pairing");
    if (last && ok(last)) return last;
  }
  throw new Error(`${what} beklenirken: ${last?.phase} ${String(last?.detail)}`);
}
async function start(cloud = true) {
  const args = ["console", "--socket", socket, "--data-dir", data];
  if (cloud) args.push("--dev-cloud-config", config);
  agent = spawn(bin("kindora-agent"), args, { stdio: ["ignore", "ignore", "pipe"] });
  agent.stderr?.on("data", (d: Buffer) => (log += d.toString()));
  await until("agent", () => true);
}
async function stop() {
  const a = agent;
  if (!a || a.exitCode !== null) return;
  await new Promise((r) => {
    a.once("exit", r);
    a.kill("SIGINT");
  });
}

before(async () => {
  await new Promise<void>((r) => proxy.listen(0, "127.0.0.1", r));
  const port = (proxy.address() as AddressInfo).port;
  writeFileSync(
    config,
    JSON.stringify({
      version: 1,
      server_url: `http://127.0.0.1:${port}`,
      dev_allow_loopback_http: true,
    }),
  );
});
after(async () => {
  await stop();
  proxy.close();
  rmSync(dir, { recursive: true, force: true });
});

test("gerçek agent: ayar yok → eşleştir → kesinti → iptal", { timeout: 120_000 }, async () => {
  // Ayar yoksa özellik kapalıdır; depo ve ağ yoktur.
  await start(false);
  assert.equal(helper("pairing-start")?.phase, "DISABLED");
  await stop();
  assert.equal(existsSync(join(data, "kindora-cloud.db")), false);

  await start();
  assert.equal((await until("eşleştirilmemiş", () => true)).phase, "UNPAIRED");
  await sleep(1000);
  assert.equal(proxied, 0, "kod istenmeden ağa çıkılmaz");

  assert.equal(helper("pairing-start")?.request_result, "accepted");
  const pending = await until("kod", (s) => s.phase === "PENDING");
  const code = String(pending.code);

  const p = await newParent("agent");
  const f = await newFamily(p.client, "Agent");
  const claim = await call(p.client, "claim_pairing_code", { p_family_id: f.family, p_code: code });
  assert.equal(claim.ok, true);
  assert.equal(claim.check_number, pending.check_number, "iki ekrandaki sayı aynı");
  const claimed = await until("onay bekleme", (s) => s.phase === "CLAIMED");
  assert.equal(claimed.code, undefined);
  assert.match(String(claimed.owner_hint), /^a\*\*\*.@example\.test$/);
  approveHere("pairing", pending.check_number, "WWWW2345EFGH6789");
  const wrong = await until("yanlış anahtar", (s) => s.detail === "wrong_approval");
  assert.equal(wrong.locally_approved, false);
  approveHere("pairing", pending.check_number, claim.approval_key);
  await until("cihazda onay", (s) => s.phase === "CLAIMED" && s.locally_approved === true);
  const ok = await call(p.client, "approve_pairing", {
    p_request_id: claim.request_id,
    p_child_id: f.child,
    p_device_name: "Oda PC",
  });
  assert.equal(ok.ok, true);
  const paired = await until("ilk eşitleme", (s) => s.phase === "PAIRED" && s.last_sync_ms != null);
  assert.equal(paired.family_name, "Agent");
  assert.equal(paired.device_name, "Oda PC");
  assert.equal(helper("pairing-start")?.request_result, "already_paired");
  assert.equal(helper("pairing-cancel")?.request_result, "not_pending");

  // Kesinti: kimlik ve yerel veri korunur, yerel özellikler çalışır.
  await stop();
  online = false;
  await start();
  const off = await until("çevrimdışı", (s) => s.detail === "offline");
  assert.equal(off.phase, "PAIRED");
  assert.notEqual(helper("screen-time"), null);
  assert.notEqual(helper("policy"), null);
  const policy = JSON.stringify((helper("policy") as Record<string, unknown>).rules);
  online = true;
  await until("yeniden eşitleme", (s) => s.detail == null && s.last_sync_ms !== paired.last_sync_ms);

  // Sunucudan iptal: cihaz öğrenir, anahtarını siler; yerel veri kalır.
  assert.equal((await call(p.client, "revoke_device", { p_device_id: ok.device_id })).ok, true);
  await stop();
  await start();
  const gone = await until("iptal", (s) => s.phase === "UNPAIRED");
  assert.equal(gone.last_result, "revoked");
  assert.deepEqual(readdirSync(join(data, "dev-device-keys")), []);
  assert.equal(JSON.stringify((helper("policy") as Record<string, unknown>).rules), policy);
  assert.notEqual(helper("screen-time"), null);

  // Yeniden eşleştir, sonra başka hesap kurtarma anahtarıyla eski bağı kapatsın.
  assert.equal(helper("recovery-start")?.request_result, "not_paired");
  assert.equal(helper("pairing-start")?.request_result, "accepted");
  const second = await until("ikinci kod", (s) => s.phase === "PENDING");
  const claim2 = await call(p.client, "claim_pairing_code", {
    p_family_id: f.family,
    p_code: second.code,
  });
  await until("ikinci onay bekleme", (s) => s.phase === "CLAIMED");
  approveHere("pairing", second.check_number, claim2.approval_key);
  await until("ikinci cihaz onayı", (s) => s.locally_approved === true);
  const ok2 = await call(p.client, "approve_pairing", {
    p_request_id: claim2.request_id,
    p_child_id: f.child,
    p_device_name: "Oda PC",
  });
  assert.equal(ok2.ok, true);
  await until("ikinci eşleşme", (s) => s.phase === "PAIRED" && s.last_sync_ms != null);

  type Rec = { phase: string; code?: string } | undefined;
  const rec = (s: Status) => s.recovery as Rec;
  const other = await newParent("claimant");
  const open = async () => {
    assert.equal(helper("recovery-start")?.request_result, "accepted");
    const s = await until("kurtarma kodu", (x) => rec(x)?.code != null);
    const c = await call(other.client, "claim_recovery_code", { p_code: rec(s)?.code });
    assert.equal(c.check_number, s.check_number);
    await until("kurtarma onayı bekleme", (x) => rec(x)?.phase === "CLAIMED");
    approveHere("recovery", s.check_number, c.approval_key);
    await until("inceleme", (x) => rec(x)?.phase === "REVIEWING");
    return c;
  };
  // Başarısız başvuru hiçbir şeyi değiştirmez.
  const lost = await open();
  assert.equal((await call(other.client, "withdraw_recovery", { p_request_id: lost.request_id })).ok, true);
  await stop();
  await start();
  const kept = await until("geri çekildi", (s) => s.recovery_result === "cancelled");
  assert.equal(kept.phase, "PAIRED");
  assert.equal(kept.family_name, "Agent");

  const won = await open();
  const released = await call(other.client, "recover_with_key", {
    p_request_id: won.request_id,
    p_recovery_key: ok2.recovery_key,
  });
  assert.equal(released.ok, true);
  await stop();
  await start();
  const freed = await until("bağ kapandı", (s) => s.phase === "UNPAIRED");
  assert.match(String(freed.last_result), /^(recovered|revoked)$/);
  assert.equal(freed.family_name, undefined);
  assert.deepEqual(readdirSync(join(data, "dev-device-keys")), []);
  assert.equal(JSON.stringify((helper("policy") as Record<string, unknown>).rules), policy);
  await stop();

  // Kayıtta kod, ad veya imza yok.
  assert.match(log, /CLOUD_PAIRED/);
  for (const s of [code, String(claim.approval_key), String(won.approval_key), "example.test", "Oda PC", "x-kindora", "Agent ", String(ok.device_id), p.email]) {
    assert.equal(log.includes(s), false, "kayda gizli değer sızdı");
  }
  // Kod diskte yok.
  for (const n of readdirSync(data).filter((x) => x.startsWith("kindora"))) {
    assert.equal(readFileSync(join(data, n)).includes(code), false, n);
  }
});
