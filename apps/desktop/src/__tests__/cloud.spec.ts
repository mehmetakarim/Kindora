import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import ParentShell from "../ParentShell.vue";
import { createDemoCloudSource } from "../cloud/demoSource";
import {
  cleanName,
  connection,
  formatKey,
  parseKey,
  parsePairingCode,
  passwordOk,
} from "../cloud/model";
import { checkConfig, createCloudSetup, isSecretKey } from "../cloud/source";
import { CloudError, type CloudSource, type Device, type Recovery } from "../cloud/types";
import { IDLE_SIGN_OUT_MS } from "../cloud/useCloud";
import CloudPanel from "../components/cloud/CloudPanel.vue";
import LocalApprovalCard from "../components/cloud/LocalApprovalCard.vue";
import { trCloud } from "../i18n/trCloud";
import { createPairingSource } from "../pairing/source";
import type { PairingSource, PairingStatus } from "../pairing/types";

const id = (n: string) => `[data-testid="${n}"]`;

function live(over: Partial<CloudSource> = {}): CloudSource {
  return { ...createDemoCloudSource(), kind: "live", ...over };
}
async function signedIn(source: CloudSource, view: "family" | "devices" = "devices") {
  await source.signIn("a@example.test", "x");
  const w = mount(CloudPanel, { props: { source, view } });
  await flushPromises();
  return w;
}

beforeEach(() => vi.useFakeTimers({ now: 1_798_000_000_000 }));
afterEach(() => vi.useRealTimers());

describe("bulut modeli", () => {
  it("kodu ve QR metnini tanır, başkasını reddeder", () => {
    for (const ok of ["abcd-2345", " ABCD 2345 ", "kindora://pair?v=1&code=ABCD-2345"])
      expect(parsePairingCode(ok)).toBe("ABCD2345");
    for (const bad of ["", "ABCD234", "ABCD0123", "kindora://pair?v=2&code=ABCD-2345", "https://x"])
      expect(parsePairingCode(bad)).toBeNull();
  });
  it("ad ve parola kuralları", () => {
    expect(cleanName("  Ali ")).toBe("Ali");
    expect(cleanName(" ")).toBeNull();
    expect(cleanName("a\nb")).toBeNull();
    expect(cleanName("🙂".repeat(60))).not.toBeNull();
    expect(cleanName("x".repeat(61))).toBeNull();
    expect(passwordOk("abcdefgh12")).toBe(true);
    expect(passwordOk("abcdefghij")).toBe(false);
  });
  it("bağlantı durumu son eşitlemeden gelir", () => {
    const d: Device = {
      id: "d",
      childId: "c",
      name: "PC",
      status: "active",
      agentVersion: "",
      pairedAt: 0,
      lastSeenAt: 1000,
    };
    expect(connection(d, 60_000)).toBe("connected");
    expect(connection(d, 3_600_000)).toBe("offline");
    expect(connection({ ...d, lastSeenAt: null }, 0)).toBe("never");
    expect(connection({ ...d, status: "revoked" }, 1000)).toBe("revoked");
  });
});

describe("yapılandırma", () => {
  const jwt = (role: string) => `eyJhbGciOiJIUzI1NiJ9.${btoa(JSON.stringify({ role }))}.x`;
  it("gizli anahtarı ve güvensiz adresi reddeder", async () => {
    expect(isSecretKey("sb_secret_x")).toBe(true);
    expect(isSecretKey(jwt("service_role"))).toBe(true);
    expect(isSecretKey(jwt("anon"))).toBe(false);
    expect(isSecretKey("sb_publishable_x")).toBe(false);
    expect(checkConfig("http://a.supabase.co", "sb_publishable_x")).toBe("insecure_url");
    expect(checkConfig("https://a.supabase.co", "sb_publishable_x")).toBeNull();
    const s = await createCloudSetup({ url: "https://a.supabase.co", key: "sb_secret_x" }, true);
    expect(s).toEqual({ state: "misconfigured", code: "secret_key_in_client" });
  });
  it("Tauri'de ayar yoksa örnek veri göstermez", async () => {
    expect(await createCloudSetup({}, true)).toEqual({ state: "unconfigured" });
    const demo = await createCloudSetup({}, false);
    expect(demo.state === "ready" && demo.source.kind).toBe("demo");
  });
});

describe("kabuk", () => {
  it("süre kuralları varsayılan sekmedir; bulut kapalıysa açıklanır", async () => {
    const w = mount(ParentShell, { props: { setup: { state: "unconfigured" } } });
    await flushPromises();
    expect(w.find(".kd-parent__main").isVisible()).toBe(true);
    await w.find(id("ptab-devices")).trigger("click");
    expect(w.find(".kd-parent__main").attributes("style")).toContain("display: none");
    expect(w.find(id("cloud-off")).text()).toBe(trCloud.unconfigured);
    w.unmount();
  });
});

describe("hesap", () => {
  it("doğrulanmamış hesap kod adımına gider; parola alanı temizlenir", async () => {
    const source = live({ signIn: () => Promise.reject(new CloudError("email_not_confirmed")) });
    const w = mount(CloudPanel, { props: { source, view: "family" } });
    await w.find(id("auth-email")).setValue("a@example.test");
    await w.find(id("auth-password")).setValue("gizli-parola-1");
    await w.find("form").trigger("submit");
    await flushPromises();
    expect(w.find(id("auth-code")).exists()).toBe(true);
    expect(w.html()).not.toContain("gizli-parola-1");
    expect(w.find(id("account")).exists()).toBe(false);
    w.unmount();
  });
  it("sıfırlama hesabın var olup olmadığını açıklamaz", async () => {
    const w = mount(CloudPanel, { props: { source: live(), view: "family" } });
    await w.find(id("to-reset")).trigger("click");
    await w.find(id("auth-email")).setValue("yok@example.test");
    await w.find("form").trigger("submit");
    await flushPromises();
    expect(w.find(id("auth-info")).text()).toBe(trCloud.auth.resetSent);
    w.unmount();
  });
  it("işlem yapılmayınca oturum kapanır ve veri ekrandan silinir", async () => {
    const w = await signedIn(live());
    expect(w.findAll(id("device"))).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(IDLE_SIGN_OUT_MS + 15_000);
    expect(w.find(id("device")).exists()).toBe(false);
    expect(w.text()).toContain(trCloud.idleSignOut);
    w.unmount();
  });
});

describe("cihazlar", () => {
  it("örnek veri ile gerçek veri ayrılır", async () => {
    const demo = await signedIn(createDemoCloudSource());
    expect(demo.find(id("cloud-demo")).exists()).toBe(true);
    expect(demo.find(id("cloud-live")).exists()).toBe(false);
    demo.unmount();
    const real = await signedIn(live());
    expect(real.find(id("cloud-demo")).exists()).toBe(false);
    expect(real.find(id("cloud-live")).text()).toBe(trCloud.live);
    real.unmount();
  });

  it("kod kullanmak yetmez: çocuk seçilip onaylanmalı", async () => {
    const approvePairing = vi.fn(() => Promise.resolve("ABCD2345EFGH6789JKLM"));
    const w = await signedIn(live({ approvePairing }));
    await w.find(id("pair-code")).setValue("abcd-2345");
    await w.find(`${id("pair")} form`).trigger("submit");
    await flushPromises();
    expect(w.find(id("check-number")).text()).toBe("042 517");
    expect(w.findAll(id("device"))).toHaveLength(1);
    const form = w.find(`${id("pending")} form`);
    await form.trigger("submit");
    expect(approvePairing).not.toHaveBeenCalled();
    expect(w.find(id("invalid")).text()).toBe(trCloud.pair.chooseChild);
    await w.find(id("pair-child")).setValue("demo-child");
    await form.trigger("submit");
    await flushPromises();
    expect(approvePairing).toHaveBeenCalledOnce();
    // Kurtarma anahtarı bir kez gösterilir; not edilince ekrandan silinir.
    expect(w.find(id("recovery-key")).text()).toContain("ABCD-2345-EFGH-6789-JKLM");
    await w.find(id("recovery-key-saved")).trigger("click");
    expect(w.html()).not.toContain("JKLM");
    w.unmount();
  });

  it("cihazda onay yoksa anahtarı gösterir ve onay düğmesi kapalıdır", async () => {
    const source = live();
    const families = source.families.bind(source);
    source.families = async () =>
      (await families()).map((f) => ({
        ...f,
        pending: f.pending.map((p) => ({ ...p, locallyApproved: false })),
      }));
    const w = await signedIn(source);
    await w.find(id("pair-code")).setValue("abcd-2345");
    await w.find(`${id("pair")} form`).trigger("submit");
    await flushPromises();
    expect(w.find(id("approval-key")).text()).toMatch(/^.{4}-.{4}-.{4}-.{4}$/);
    expect(w.find(id("local-wait")).exists()).toBe(true);
    expect(w.find(id("approve")).attributes("disabled")).toBeDefined();
    w.unmount();
  });

  it("başka hesabın başvurusunu sahibine gösterir; itiraz edilebilir", async () => {
    const objectRecovery = vi.fn(() => Promise.resolve());
    const source = live({ objectRecovery });
    const deviceId = (await source.families())[0]?.devices[0]?.id ?? "";
    source.recoveries = () =>
      Promise.resolve({
        mine: [],
        notices: [{ id: "r1", deviceId, createdAt: 0, objected: false }],
      });
    const w = await signedIn(source);
    expect(w.find(id("notice")).text()).toContain(trCloud.devices.notice);
    await w.find(id("object")).trigger("click");
    await flushPromises();
    expect(objectRecovery).toHaveBeenCalledWith("r1");
    w.unmount();
  });

  it("kaldırma onay ister", async () => {
    const w = await signedIn(live());
    await w.find(id("remove")).trigger("click");
    expect(w.text()).toContain(trCloud.devices.removeAsk);
    expect(w.find(id("connection")).text()).toBe(trCloud.devices.connection.connected);
    await w.find(id("remove-yes")).trigger("click");
    await flushPromises();
    expect(w.find(id("connection")).text()).toBe(trCloud.devices.connection.revoked);
    expect(w.find(id("remove")).exists()).toBe(false);
    w.unmount();
  });

  it("yanıt gelmezse başarı ya da başarısızlık demez", async () => {
    const revokeDevice = () => Promise.reject(new CloudError("offline"));
    const w = await signedIn(live({ revokeDevice }));
    await w.find(id("remove")).trigger("click");
    await w.find(id("remove-yes")).trigger("click");
    await flushPromises();
    expect(w.find(id("cloud-message")).text()).toBe(trCloud.unverified);
    w.unmount();
  });

  it("yenileme başarısızsa son liste kalır ve bu söylenir", async () => {
    const source = live();
    const w = await signedIn(source);
    source.families = () => Promise.reject(new CloudError("offline"));
    await vi.advanceTimersByTimeAsync(15_000);
    expect(w.find(id("cloud-load-error")).text()).toContain(trCloud.stale);
    expect(w.findAll(id("device"))).toHaveLength(1);
    w.unmount();
  });

  it("başka kullanıcının geç gelen yanıtı gösterilmez", async () => {
    const source = live();
    const old = await source.families();
    let release: () => void = () => undefined;
    source.families = () =>
      new Promise(
        (r) =>
          (release = () => {
            r(old);
          }),
      );
    const w = await signedIn(source);
    const late = release;
    await source.signOut();
    await source.signIn("b@example.test", "x");
    late();
    await flushPromises();
    expect(w.find(id("device")).exists()).toBe(false);
    w.unmount();
  });
});

describe("sahiplik kurtarma", () => {
  const mine: Recovery[] = [
    { id: "r1", status: "reviewing", checkNumber: "012345", createdAt: 1_797_000_000_000 },
  ];
  it("anahtar biçimi", () => {
    expect(parseKey(" abcd-2345-efgh-6789 ", 16)).toBe("ABCD2345EFGH6789");
    expect(parseKey("ABCD2345EFGH6789", 20)).toBeNull();
    expect(parseKey("ABCD2345EFGH678O", 16)).toBeNull();
    expect(formatKey("ABCD2345EF")).toBe("ABCD-2345-EF");
  });
  it("yanlış anahtar başarı gibi görünmez; destek kapalı olduğu söylenir", async () => {
    const recoverWithKey = vi.fn(() => Promise.reject(new CloudError("wrong_recovery_key")));
    const w = await signedIn(
      live({ recoverWithKey, recoveries: () => Promise.resolve({ mine, notices: [] }) }),
    );
    expect(w.find(id("recovery-support")).text()).toContain("henüz açık değil");
    const form = w.find(`${id("recovery-item")} form`);
    await form.trigger("submit");
    expect(recoverWithKey).not.toHaveBeenCalled();
    await w.find(id("recovery-key-input")).setValue("abcd-2345-efgh-6789-jklm");
    await form.trigger("submit");
    await flushPromises();
    expect(recoverWithKey).toHaveBeenCalledWith("r1", "ABCD2345EFGH6789JKLM");
    expect(w.find(id("cloud-message")).text()).toBe(trCloud.errors.wrong_recovery_key);
    w.unmount();
  });
});

describe("bu bilgisayardaki onay", () => {
  const claimed: PairingStatus = {
    phase: "CLAIMED",
    check_number: "012345",
    owner_hint: "y***n@example.test",
    locally_approved: false,
  };
  async function card(first: PairingStatus, over: Partial<PairingSource> = {}) {
    const s = { value: first };
    const source: PairingSource = {
      ...createPairingSource(false),
      status: () => Promise.resolve(s.value),
      ...over,
    };
    const w = mount(LocalApprovalCard, { props: { source } });
    await flushPromises();
    return { s, w };
  }
  it("onay beklenmiyorsa görünmez", async () => {
    const { w } = await card({ phase: "PAIRED" });
    expect(w.find(id("local-approval")).exists()).toBe(false);
    w.unmount();
  });
  it("hesabı gösterip uyarır; yazmak onaylandı demek değildir", async () => {
    const approve = vi.fn(() => Promise.resolve());
    const { s, w } = await card(claimed, { approve });
    expect(w.find(id("local-owner")).text()).toContain("y***n@example.test");
    expect(w.text()).toContain(trCloud.local.wrong);
    await w.find("form").trigger("submit");
    expect(w.find(id("local-problem")).text()).toBe(trCloud.local.invalid);
    expect(approve).not.toHaveBeenCalled();
    await w.find(id("local-key")).setValue("abcd-2345-efgh-6789");
    await w.find("form").trigger("submit");
    await flushPromises();
    expect(approve).toHaveBeenCalledWith("pairing", "012345", "ABCD2345EFGH6789");
    expect(w.find(id("local-sent")).exists()).toBe(true);
    expect(w.find(id("local-approved")).exists()).toBe(false);
    s.value = { ...claimed, locally_approved: true };
    await vi.advanceTimersByTimeAsync(3000);
    expect(w.find(id("local-approved")).exists()).toBe(true);
    w.unmount();
  });
  it("yönetici izni yoksa ne yapılacağını söyler", async () => {
    // Tauri komutları hatayı düz metin kodla reddeder.
    // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
    const { w } = await card(claimed, { approve: () => Promise.reject("write_denied") });
    await w.find(id("local-key")).setValue("ABCD2345EFGH6789");
    await w.find("form").trigger("submit");
    await flushPromises();
    expect(w.find(id("local-problem")).text()).toBe(trCloud.local.problems.write_denied);
    w.unmount();
  });
});
