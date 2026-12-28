import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import PairingCard from "../components/PairingCard.vue";
import { trPairing } from "../i18n/trPairing";
import { pairingUri, qrPath } from "../pairing/qr";
import type { PairingSource, PairingStatus } from "../pairing/types";

const id = (n: string) => `[data-testid="${n}"]`;
const pending: PairingStatus = {
  phase: "PENDING",
  code: "ABCD2345",
  check_number: "012345",
  expires_in_secs: 10,
};
function source(first: PairingStatus) {
  const s = { value: first, polls: 0 };
  const src: PairingSource = {
    kind: "tauri",
    status: () => {
      s.polls++;
      return Promise.resolve(s.value);
    },
    start: () => Promise.resolve((s.value = pending)),
    cancel: () => Promise.resolve((s.value = { phase: "UNPAIRED", last_result: "cancelled" })),
    startRecovery: () =>
      Promise.resolve((s.value = { ...s.value, recovery: { phase: "PENDING", code: "RECV2345" } })),
    approve: () => Promise.reject(new Error("çocuk ekranı onay veremez")),
  };
  return { s, src };
}
async function show(first: PairingStatus) {
  const { s, src } = source(first);
  const w = mount(PairingCard, { props: { source: src } });
  await flushPromises();
  return { s, src, w };
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("çocuk eşleştirme ekranı", () => {
  it("kod, QR ve denetim sayısını gösterir; süre dolunca kodu gizler", async () => {
    const { w, s } = await show({ phase: "UNPAIRED" });
    expect(w.find(id("pairing-code")).exists()).toBe(false);
    await w.find(id("pairing-start")).trigger("click");
    await flushPromises();
    expect(w.find(id("pairing-code")).text()).toBe("ABCD-2345");
    expect(w.find(id("pairing-check")).text()).toBe("012 345");
    expect(w.find(`${id("pairing-qr")} path`).attributes("d")).toMatch(/^M\d/);
    s.value = { ...pending, expires_in_secs: 0 };
    await vi.advanceTimersByTimeAsync(3000);
    expect(w.find(id("pairing-code")).exists()).toBe(false);
    expect(w.find(id("pairing-nocode")).text()).toBe(trPairing.expired);
    w.unmount();
  });
  it("kod kullanılınca kodu gizler, sayıyı gösterir", async () => {
    const { w } = await show({ phase: "CLAIMED", check_number: "012345", expires_in_secs: 60 });
    expect(w.find(id("pairing-qr")).exists()).toBe(false);
    expect(w.find(id("pairing-check")).exists()).toBe(true);
    w.unmount();
  });
  it("eşleşmiş cihazda kaldırma ya da yeniden eşleştirme düğmesi yoktur", async () => {
    const { w } = await show({ phase: "PAIRED", family_name: "Aile", child_name: "Çocuk" });
    // Tek düğme kurtarma kodu ister; o da bir şeyi değiştirmez.
    expect(w.findAll("button").map((b) => b.attributes("data-testid"))).toEqual(["recovery-start"]);
    expect(w.find(id("pairing-facts")).text()).toContain("Aile");
    w.unmount();
  });
  it("iptal edilince yerel verinin değişmediğini söyler", async () => {
    const { w } = await show({ phase: "UNPAIRED", last_result: "revoked" });
    expect(w.find(id("pairing-result")).text()).toContain("Yerel kurallar");
    w.unmount();
  });
  it("agent hatası çökmez ve ekran kapanınca sorgu durur", async () => {
    const { src, s } = source({ phase: "UNPAIRED" });
    // Tauri komutları hatayı düz metin kodla reddeder.
    // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
    src.status = () => Promise.reject("agent_unreachable");
    const w = mount(PairingCard, { props: { source: src } });
    await flushPromises();
    expect(w.find(id("problem")).text()).toBe(trPairing.detail.agent_unreachable);
    w.unmount();
    s.polls = 0;
    await vi.advanceTimersByTimeAsync(30_000);
    expect(s.polls).toBe(0);
  });
  it("bağlanılacak hesabı gösterir ve yanlış hesap için uyarır", async () => {
    const { w, s } = await show({
      phase: "CLAIMED",
      check_number: "012345",
      owner_hint: "y***n@example.test",
      locally_approved: false,
    });
    expect(w.find(id("pairing-owner")).text()).toContain("y***n@example.test");
    expect(w.find(id("pairing-owner")).text()).toContain(trPairing.ownerWarning);
    expect(w.find(id("pairing-step")).text()).toBe(trPairing.waitLocal);
    s.value = { ...s.value, locally_approved: true };
    await vi.advanceTimersByTimeAsync(3000);
    expect(w.find(id("pairing-step")).text()).toBe(trPairing.waitParent);
    w.unmount();
  });
  it("yönetici hesabında reddi anlaşılır yazar; bilinmeyen kodu göstermez", async () => {
    const { src } = source({ phase: "UNPAIRED" });
    src.start = () =>
      Promise.resolve({ phase: "UNPAIRED", request_result: "account_not_supported" });
    const w = mount(PairingCard, { props: { source: src } });
    await flushPromises();
    await w.find(id("pairing-start")).trigger("click");
    await flushPromises();
    await vi.advanceTimersByTimeAsync(6000);
    expect(w.find(id("problem")).text()).toBe(trPairing.detail.account_not_supported);
    w.unmount();
    const other = await show({ phase: "UNPAIRED", detail: "xyz_internal_7" });
    expect(other.w.find(id("problem")).text()).toBe(trPairing.problem);
    expect(other.w.text()).not.toContain("xyz_internal_7");
    other.w.unmount();
  });
  it("kurtarma: kod gösterir, başarısız başvuruda bir şey değişmediğini söyler", async () => {
    const { w, s } = await show({ phase: "PAIRED", family_name: "Aile" });
    await w.find(id("recovery-start")).trigger("click");
    await flushPromises();
    expect(w.find(id("recovery-code")).text()).toBe("RECV-2345");
    s.value = { phase: "PAIRED", family_name: "Aile", recovery_result: "denied" };
    await vi.advanceTimersByTimeAsync(3000);
    expect(w.find(id("recovery-code")).exists()).toBe(false);
    expect(w.find(id("recovery-result")).text()).toBe(trPairing.recovery.result.denied);
    expect(w.find(id("pairing-facts")).text()).toContain("Aile");
    w.unmount();
  });
  it("QR yalnız ekrandaki kodu taşır", () => {
    expect(pairingUri("ABCD2345")).toBe("kindora://pair?v=1&code=ABCD-2345");
    expect(qrPath(pairingUri("ABCD2345")).size).toBeGreaterThanOrEqual(21);
  });
});
