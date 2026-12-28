import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { after, before, test } from "node:test";
import {
  call,
  FakeDevice,
  mailCode,
  newClient,
  newFamily,
  newParent,
  PASSWORD,
  post,
  run,
  stack,
} from "./lib.ts";

let a: Awaited<ReturnType<typeof newParent>>;
let b: Awaited<ReturnType<typeof newParent>>;
let fa: Awaited<ReturnType<typeof newFamily>>;
let fb: Awaited<ReturnType<typeof newFamily>>;

before(async () => {
  [a, b] = await Promise.all([newParent("a"), newParent("b")]);
  [fa, fb] = await Promise.all([newFamily(a.client, "A"), newFamily(b.client, "B")]);
});
after(async () => {
  await Promise.all([a.client.auth.signOut(), b.client.auth.signOut()]);
});

async function pair(d: FakeDevice, p = a, f = fa) {
  const s = await d.start();
  assert.equal(s.status, 200);
  const c = await call(p.client, "claim_pairing_code", { p_family_id: f.family, p_code: s.body.code });
  assert.equal(c.ok, true);
  assert.equal((await d.approve(c.approval_key)).status, 200);
  const ok = await call(p.client, "approve_pairing", {
    p_request_id: c.request_id,
    p_child_id: f.child,
    p_device_name: "Oda PC",
  });
  assert.equal(ok.ok, true);
  return { pairingId: s.body.pairing_id, deviceId: ok.device_id as string, code: s.body.code, recoveryKey: ok.recovery_key };
}

test("hesap: doğrulanmadan oturum açılamaz, zayıf parola reddedilir", async () => {
  const email = `unverified-${run}@example.test`;
  const c = newClient();
  const up = await c.auth.signUp({ email, password: PASSWORD });
  assert.equal(up.error, null);
  assert.equal(up.data.session, null);
  const early = await c.auth.signInWithPassword({ email, password: PASSWORD });
  assert.equal(early.error?.code, "email_not_confirmed");
  const wrong = await c.auth.verifyOtp({ email, token: "000000", type: "signup" });
  assert.notEqual(wrong.error, null);
  const weak = await c.auth.signUp({ email: `weak-${run}@example.test`, password: "kısa1" });
  assert.equal(weak.error?.code, "weak_password");
  // Var olan hesapla yeniden kayıt hesabın varlığını açık etmez.
  const again = await c.auth.signUp({ email: a.email, password: PASSWORD });
  assert.equal(again.error, null);
  assert.equal(again.data.session, null);
});

test("hesap: oturum açma, yenileme, parola sıfırlama, çıkış", async () => {
  const p = await newParent("reset");
  const c = newClient();
  assert.equal((await c.auth.signInWithPassword({ email: p.email, password: PASSWORD })).error, null);
  const refreshed = await c.auth.refreshSession();
  assert.equal(refreshed.error, null);

  assert.equal((await c.auth.resetPasswordForEmail(p.email)).error, null);
  const r = newClient();
  const token = await mailCode(p.email, 2);
  assert.equal((await r.auth.verifyOtp({ email: p.email, token, type: "recovery" })).error, null);
  const next = `${PASSWORD}-2`;
  assert.equal((await r.auth.updateUser({ password: next })).error, null);
  assert.equal((await r.auth.signOut({ scope: "others" })).error, null);
  // Eski oturum yenilenemez, eski parola ve kullanılmış kod geçmez.
  assert.notEqual((await c.auth.refreshSession()).error, null);
  const old = await newClient().auth.signInWithPassword({ email: p.email, password: PASSWORD });
  assert.equal(old.error?.code, "invalid_credentials");
  assert.notEqual((await newClient().auth.verifyOtp({ email: p.email, token, type: "recovery" })).error, null);
  assert.equal((await newClient().auth.signInWithPassword({ email: p.email, password: next })).error, null);
  // Oturum var ama aile yok: hiçbir şey görünmez.
  assert.deepEqual((await r.from("devices").select("*")).data, []);
});

test("yalıtım: API üzerinden B, A'nın verisine ulaşamaz", async () => {
  const d = await FakeDevice.create();
  const { deviceId } = await pair(d);
  for (const t of ["families", "family_members", "children", "devices", "audit_events"]) {
    const col = t === "families" ? "id" : "family_id";
    const r = await b.client.from(t).select("*").eq(col, fa.family);
    assert.deepEqual(r.data, [], t);
  }
  assert.equal((await call(b.client, "revoke_device", { p_device_id: deviceId })).error, "not_authorized");
  const add = await b.client.from("children").insert({ family_id: fa.family, display_name: "x" });
  assert.equal(add.error?.code, "42501");
  const anon = await newClient().from("families").select("*");
  assert.notEqual(anon.error, null);
  // Ebeveyn oturumu cihaz işlevini doğrudan çağıramaz.
  const direct = await a.client.rpc("device_api_sync", {
    p_thumbprint: d.thumb,
    p_nonce: "x",
    p_agent_version: "1",
  });
  assert.notEqual(direct.error, null);
});

test("eşleştirme: uçtan uca, tek kullanım, iptal, başka aileye aktarma", async () => {
  const d = await FakeDevice.create();
  const { pairingId, deviceId, code } = await pair(d);
  const st = await d.send("pairing-status", { pairing_id: pairingId });
  assert.equal(st.body.status, "approved");
  assert.equal(st.body.device_id, deviceId);
  assert.equal(st.body.family_name, "A");
  const again = await call(b.client, "claim_pairing_code", { p_family_id: fb.family, p_code: code });
  assert.equal(again.error, "invalid_code");

  assert.equal((await d.send("sync", { agent_version: "0.1.0" })).body.device_id, deviceId);
  const row = await a.client.from("devices").select("status,last_seen_at").eq("id", deviceId).single();
  assert.notEqual(row.data?.last_seen_at, null);

  // Ebeveynin çıkış yapması cihazın yetkisini etkilemez.
  const other = newClient();
  await other.auth.signInWithPassword({ email: a.email, password: PASSWORD });
  await other.auth.signOut({ scope: "local" });
  assert.equal((await d.send("sync", { agent_version: "0.1.0" })).status, 200);

  assert.equal((await call(a.client, "revoke_device", { p_device_id: deviceId })).ok, true);
  const revoked = await d.send("sync", { agent_version: "0.1.0" });
  assert.equal(revoked.status, 403);
  assert.equal(revoked.body.error, "device_revoked");
  assert.equal((await d.start()).body.error, "key_reused");

  // Başka aile: yeni anahtarla yeni cihaz kaydı.
  const d2 = await FakeDevice.create();
  const moved = await pair(d2, b, fb);
  assert.notEqual(moved.deviceId, deviceId);
  assert.equal((await d2.send("sync", { agent_version: "0.1.0" })).status, 200);
});

test("sahiplenme: kod, hesap, cihaz onayı ve yönetici hesabı tek başına yetmez", async () => {
  const d = await FakeDevice.create();
  const s = await d.start();
  // Kodu bilen ama hesabı olmayan süreç hiçbir şey yapamaz.
  const anon = await newClient().rpc("claim_pairing_code", { p_family_id: fa.family, p_code: s.body.code });
  assert.notEqual(anon.error, null);
  assert.equal((await d.approve("ABCD2345EFGH6789")).body.error, "pairing_closed");
  const c = await call(a.client, "claim_pairing_code", { p_family_id: fa.family, p_code: s.body.code });
  const approve = (p: typeof a) =>
    call(p.client, "approve_pairing", {
      p_request_id: c.request_id,
      p_child_id: fa.child,
      p_device_name: "PC",
    });
  assert.equal((await approve(a)).error, "local_approval_required");
  // Kod onay anahtarı değildir; yönetici türü doğru anahtarla da geçmez.
  assert.equal((await d.approve(s.body.code)).body.error, "wrong_approval");
  const admin = await d.approve(c.approval_key, "pairing", "administrator");
  assert.deepEqual([admin.status, admin.body.error], [403, "account_not_supported"]);
  // Anahtar başka cihazın imzasıyla işe yaramaz.
  assert.equal((await (await FakeDevice.create()).approve(c.approval_key)).status, 401);
  assert.equal((await d.send("sync", { agent_version: "1" })).status, 401);
  assert.equal((await d.approve(c.approval_key)).status, 200);
  assert.equal((await approve(b)).error, "not_authorized");
  assert.equal((await approve(a)).ok, true);
  assert.equal((await d.approve(c.approval_key)).body.error, "pairing_closed");
});

test("kurtarma: anahtarla bağ kapanır, cihaz ve veri devredilmez", async () => {
  const d = await FakeDevice.create();
  const { deviceId, recoveryKey } = await pair(d);
  const rec = await d.send("recovery-start", {});
  assert.equal(rec.status, 200);
  const c = await call(b.client, "claim_recovery_code", { p_code: rec.body.code });
  const use = (key: unknown, p = b) =>
    call(p.client, "recover_with_key", { p_request_id: c.request_id, p_recovery_key: key });
  assert.equal((await use(recoveryKey)).error, "recovery_closed");
  assert.equal((await d.approve(c.approval_key, "recovery")).status, 200);
  assert.equal((await use("ABCD2345EFGH6789JKLM")).error, "wrong_recovery_key");
  assert.equal((await use(recoveryKey, a)).error, "not_authorized");
  assert.equal((await d.send("sync", { agent_version: "1" })).status, 200);
  // Eşzamanlı kullanımda anahtar bir kez geçer.
  const both = await Promise.all([use(recoveryKey), use(recoveryKey)]);
  assert.equal(both.filter((x) => x.ok).length, 1);
  const st = await d.send("recovery-status", { recovery_id: rec.body.recovery_id });
  assert.equal(st.body.status, "released");
  assert.equal((await d.send("sync", { agent_version: "1" })).body.error, "device_revoked");
  assert.equal((await d.start()).body.error, "key_reused");
  assert.deepEqual((await b.client.from("devices").select("id").eq("id", deviceId)).data, []);
  const old = await a.client.from("devices").select("status").eq("id", deviceId).single();
  assert.equal(old.data?.status, "revoked");
  // Yeni sahiplenme yeni anahtar ve bütün kanıtlarla baştan başlar.
  assert.notEqual((await pair(await FakeDevice.create(), b, fb)).deviceId, deviceId);
});

test("cihaz ucu: sahte, bayat, yinelenen ve bozuk istekler reddedilir", async () => {
  const d = await FakeDevice.create();
  const { deviceId } = await pair(d);
  const body = JSON.stringify({ agent_version: "0.1.0" });
  const good = await d.sign("sync", body);
  assert.equal((await post("sync", body, good)).status, 200);
  assert.equal((await post("sync", body, good)).body.error, "replayed");

  // Başka işlem, başka gövde, başka anahtar, imzasız.
  const s = await d.sign("sync", body);
  assert.equal((await post("pairing-status", body, s)).status, 401);
  assert.equal((await post("sync", JSON.stringify({ agent_version: "9" }), s)).status, 401);
  const thief = await FakeDevice.create();
  const forged = { ...(await thief.sign("sync", body)), "x-kindora-key": d.thumb };
  assert.equal((await post("sync", body, forged)).status, 401);
  assert.equal((await post("sync", body, {})).status, 401);
  // Cihaz kimliğini bilmek yetki vermez.
  assert.equal((await thief.send("sync", { agent_version: "1", device_id: deviceId })).status, 401);
  // Ebeveyn belirteci cihaz kimliği yerine geçmez.
  const token = (await a.client.auth.getSession()).data.session?.access_token ?? "";
  assert.equal((await post("sync", body, { authorization: `Bearer ${token}` })).status, 401);

  const stale = await d.sign("sync", body, { at: Date.now() - 6 * 60_000 });
  const r = await post("sync", body, stale);
  assert.equal(r.body.error, "stale_timestamp");
  assert.ok(Math.abs(Number(r.body.server_time_ms) - Date.now()) < 60_000);

  assert.equal((await d.send("sync", { agent_version: "1", extra: 1 })).body.error, "invalid_body");
  const big = "x".repeat(3000);
  assert.equal((await post("sync", big, await d.sign("sync", big))).status, 413);
  assert.equal((await d.send("unknown", {})).status, 404);
  // Anahtarın sahibi olmadan eşleştirme açılamaz.
  const start = JSON.stringify({
    public_key: d.publicKey,
    device_name: "x",
    platform: "dev",
    agent_version: "1",
  });
  assert.equal((await post("pairing-start", start, await thief.sign("pairing-start", start))).status, 401);
});

test("kaba kuvvet: 10 denemeden sonra doğru kod da kabul edilmez", async () => {
  const p = await newParent("brute");
  const f = await newFamily(p.client, "Kaba");
  const code = String((await (await FakeDevice.create()).start()).body.code);
  const guess = () =>
    [...randomBytes(8)].map((x) => "23456789ABCDEFGHJKLMNPQRSTUVWXYZ"[x & 31]).join("");
  // Eşzamanlı denemeler de sınırı aşamaz.
  const tries = await Promise.all(
    Array.from({ length: 14 }, () =>
      call(p.client, "claim_pairing_code", { p_family_id: f.family, p_code: guess() })),
  );
  assert.equal(tries.filter((t) => t.error === "invalid_code").length, 10);
  assert.equal(tries.filter((t) => t.error === "rate_limited").length, 4);
  const real = await call(p.client, "claim_pairing_code", { p_family_id: f.family, p_code: code });
  assert.equal(real.error, "rate_limited");
});

test("eşzamanlı kullanım: aynı kodu yalnız bir aile alır", async () => {
  const code = (await (await FakeDevice.create()).start()).body.code;
  const r = await Promise.all([
    call(a.client, "claim_pairing_code", { p_family_id: fa.family, p_code: code }),
    call(b.client, "claim_pairing_code", { p_family_id: fb.family, p_code: code }),
  ]);
  assert.equal(r.filter((x) => x.ok).length, 1);
});

test("private şeması API'de yok", async () => {
  const r = await fetch(`${stack.url}/rest/v1/rate_events`, {
    headers: { apikey: stack.key, "accept-profile": "private" },
  });
  assert.ok(r.status >= 400);
});
