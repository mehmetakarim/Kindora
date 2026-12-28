// Ebeveyn panelinin GERÇEK veri katmanı (apps/desktop/src/cloud) gerçek yerel
// Supabase'e karşı: arayüzün kullandığı sorgular, hata kodları ve oturum akışı.
import assert from "node:assert/strict";
import { test } from "node:test";
import { createSupabaseSource } from "../../../apps/desktop/src/cloud/supabaseSource.ts";
import { FakeDevice, mailCode, PASSWORD, run, stack } from "./lib.ts";

const code = (c: string) => (e: unknown) => (e as { code?: string }).code === c;

test("panel: hesap → aile → çocuk → eşleştirme → kaldırma → parola sıfırlama", async () => {
  const s = createSupabaseSource(stack.url, stack.key);
  const email = `panel-${run}@example.test`;
  const seen: (string | null)[] = [];
  s.onSession((e) => seen.push(e));

  await assert.rejects(s.signIn(email, PASSWORD), code("invalid_credentials"));
  await s.signUp(email, PASSWORD, "Panel");
  await assert.rejects(s.signIn(email, PASSWORD), code("email_not_confirmed"));
  await assert.rejects(s.confirmSignUp(email, "000000"), code("invalid_otp"));
  await s.confirmSignUp(email, await mailCode(email));
  assert.equal(seen.at(-1), email);
  // Var olan adresle yeniden kayıt aynı yanıtı alır (hesap varlığı açıklanmaz).
  await createSupabaseSource(stack.url, stack.key).signUp(email, PASSWORD, "Panel");

  assert.deepEqual(await s.families(), []);
  await s.createFamily("Panel ailesi");
  const [family] = await s.families();
  assert.ok(family);
  assert.equal(family.name, "Panel ailesi");
  await s.addChild(family.id, "Birinci");
  const child = (await s.families())[0]?.children[0];
  assert.ok(child);
  await s.renameChild(child.id, "Deniz");
  await assert.rejects(s.addChild(family.id, "   "), code("unknown"));

  const d = await FakeDevice.create();
  const started = await d.start();
  await assert.rejects(s.claimCode(family.id, "ZZZZZZZZ"), code("invalid_code"));
  const claimed = await s.claimCode(family.id, started.body.code as string);
  const pending = (await s.families())[0]?.pending[0];
  assert.ok(pending);
  assert.match(pending.checkNumber, /^\d{6}$/);
  assert.deepEqual((await s.families())[0]?.devices, []);
  assert.equal(pending.id, claimed.requestId);
  assert.equal(pending.locallyApproved, false);
  await assert.rejects(
    s.approvePairing(pending.id, child.id, "Oda PC"),
    code("local_approval_required"),
  );
  assert.equal((await d.approve(claimed.approvalKey)).status, 200);
  assert.equal((await s.families())[0]?.pending[0]?.locallyApproved, true);
  const firstKey = await s.approvePairing(pending.id, child.id, "Oda PC");
  assert.match(firstKey, /^[2-9A-Z]{20}$/);
  const after = (await s.families())[0];
  assert.deepEqual(after?.pending, []);
  const device = after.devices[0];
  assert.ok(device);
  assert.equal(device.name, "Oda PC");
  assert.equal(device.childId, child.id);
  assert.equal(after.children[0]?.name, "Deniz");
  const recoveryKey = await s.rotateRecoveryKey(device.id);
  assert.notEqual(recoveryKey, firstKey);

  // Kurtarma başvurusu (burada aynı hesapla): bildirim, itiraz, geri çekme.
  const open = async () => {
    const r = await d.send("recovery-start", {});
    const c = await s.claimRecovery(r.body.code as string);
    assert.equal((await d.approve(c.approvalKey, "recovery")).status, 200);
    return c.requestId;
  };
  const first = await open();
  let list = await s.recoveries();
  assert.equal(list.mine[0]?.status, "reviewing");
  assert.deepEqual(
    list.notices.map((n) => [n.id, n.deviceId, n.objected]),
    [[first, device.id, false]],
  );
  await s.objectRecovery(first);
  assert.equal((await s.recoveries()).notices[0]?.objected, true);
  await assert.rejects(s.recoverWithKey(first, firstKey), code("wrong_recovery_key"));
  await s.withdrawRecovery(first);
  list = await s.recoveries();
  assert.equal(list.mine[0]?.status, "cancelled");
  assert.deepEqual(list.notices, []);
  assert.equal((await s.families())[0]?.devices[0]?.status, "active");

  await s.revokeDevice(device.id);
  await assert.rejects(s.revokeDevice(device.id), code("already_revoked"));
  assert.equal((await s.families())[0]?.devices[0]?.status, "revoked");

  await s.signOut();
  assert.equal(seen.at(-1), null);
  assert.deepEqual(await s.families().catch(() => []), []);

  // Parola sıfırlama: kod tek başına arayüzde oturum açmaz.
  await s.requestReset(email);
  const reset = await mailCode(email, 2);
  const before = seen.length;
  await assert.rejects(s.completeReset(email, reset, "kisa"), code("weak_password"));
  assert.ok(seen.slice(before).every((e) => e === null));
  await s.completeReset(email, reset, `${PASSWORD}-yeni9`);
  assert.equal(seen.at(-1), email);
  await s.signOut();
  await assert.rejects(s.signIn(email, PASSWORD), code("invalid_credentials"));
  await s.signIn(email, `${PASSWORD}-yeni9`);
  await s.signOut();
});
