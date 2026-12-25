import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App.vue";
import {
  filizLine,
  formatLongDuration,
  kindoraStatus,
  RESTRICTION_STALE_MS,
  restrictionCountdown,
  restrictionDiagText,
} from "../agent/presentation";
import type { AgentView, RestrictionState } from "../agent/types";
import { INVALID_DATA_MESSAGE } from "../composables/useAgent";
import { tr } from "../i18n/tr";
import { baseView, connectedView, fakeSource, restriction, screenTime } from "./fixtures";

const T0 = 1_800_000_000_000;

function restricted(remaining_ms: number, at = T0): AgentView {
  return connectedView({
    screen_time: screenTime({ computed_at_ms: at }),
    restriction: restriction({ state: "RESTRICTED", remaining_ms, computed_at_ms: at }),
  });
}
function withState(state: RestrictionState, detail?: string): AgentView {
  return connectedView({
    screen_time: screenTime(),
    restriction: restriction(detail === undefined ? { state } : { state, detail }),
  });
}

beforeEach(() => {
  window.localStorage.clear();
});
afterEach(() => {
  vi.useRealTimers();
  window.localStorage.clear();
});

describe("status presentation", () => {
  it("formats today's usage as a sentence", () => {
    expect(formatLongDuration(0)).toBe("1 dakikadan az");
    expect(formatLongDuration(59)).toBe("1 dakikadan az");
    expect(formatLongDuration(24 * 60)).toBe("24 dakika");
    expect(formatLongDuration(7200)).toBe("2 saat");
    expect(formatLongDuration(84 * 60 + 30)).toBe("1 saat 24 dakika");
    const v = withState("FREE");
    v.screen_time = screenTime({
      today: { ...screenTime().today, active_secs: 84 * 60 },
    });
    expect(kindoraStatus(v, T0).usage).toBe("Bugün bilgisayarını 1 saat 24 dakika kullandın.");
  });

  it("says whether usage is being counted right now", () => {
    const line = (state: "ACTIVE" | "IDLE" | "SESSION_LOCKED" | "SUSPENDED" | "UNKNOWN") => {
      const v = withState("FREE");
      v.screen_time = screenTime({ state });
      return kindoraStatus(v, T0).tracking;
    };
    expect(line("ACTIVE")).toBe("Kindora şu anda kullanımını takip ediyor.");
    expect(line("IDLE")).toContain("boştasın");
    expect(line("SESSION_LOCKED")).toContain("kilitli");
    expect(line("SUSPENDED")).toContain("uyku");
    expect(line("UNKNOWN")).toContain("ölçemiyor");
  });

  it("shows the policy result whatever the restriction engine's own state is", () => {
    // Mola ekranı kapalı / desteklenmiyor / serbest: kartın ana durumu aynıdır.
    for (const state of ["FREE", "DISABLED", "UNSUPPORTED"] as const) {
      expect(kindoraStatus(withState(state), T0)).toMatchObject({
        kind: "ALLOWED",
        tone: "success",
        title: tr.status.title.ALLOWED,
        countdown: null,
        breakSource: null,
        notes: [],
      });
    }
    // Çocuk tarafında danger tonu yok.
    for (const s of ["FREE", "RESTRICTED", "DISABLED", "UNSUPPORTED", "UNAVAILABLE"] as const) {
      const v = s === "RESTRICTED" ? restricted(1000) : withState(s);
      expect(["success", "warning", "info", "neutral"]).toContain(kindoraStatus(v, T0).tone);
    }
  });

  it("says so when the break screen state is unknown instead of implying there is none", () => {
    const unknown = [
      connectedView({ screen_time: screenTime(), restriction: null }),
      withState("UNAVAILABLE", "engine_not_ready"),
    ];
    for (const v of unknown) {
      const s = kindoraStatus(v, T0);
      expect(s.kind).toBe("ALLOWED");
      expect(s.notes).toEqual([tr.status.notes.restrictionUnknown]);
    }
  });

  it("shows no usage figures without the agent", () => {
    for (const v of [
      baseView({ link: "disconnected", attempt: 1, retry_in_ms: 250, last_success_ms: 5 }),
      baseView({ link: "unauthorized", attempt: 1 }),
      baseView({ helper: "missing", link: "disconnected" }),
    ]) {
      const s = kindoraStatus(v, T0);
      expect(s.kind).toBe("NO_LINK");
      expect(s.title).toBe("Kindora bağlantısı geçici olarak kullanılamıyor.");
      expect(s.usage).toBeNull();
      expect(s.tracking).toBeNull();
      expect(s.countdown).toBeNull();
    }
    expect(kindoraStatus(baseView(), T0).kind).toBe("STARTING");
    expect(kindoraStatus(restricted(5000), T0).usage).not.toBeNull();
    const closing = { ...restricted(5000), closing: true };
    expect(kindoraStatus(closing, T0)).toMatchObject({ kind: "CLOSING", usage: null });
    // Bağlı ama kullanım süresi yok: sayı yerine açık cümle.
    const noUsage = connectedView({ restriction: restriction() });
    expect(kindoraStatus(noUsage, T0)).toMatchObject({
      kind: "UNAVAILABLE",
      facts: [],
      ratio: null,
      meta: null,
      usage: null,
      tracking: tr.status.usageUnavailable,
    });
  });
});

describe("restriction countdown", () => {
  it("shows the agent's remaining time", () => {
    const v = restricted(155_000);
    expect(restrictionCountdown(v.restriction, T0)).toEqual({ secs: 155, stale: false });
    expect(kindoraStatus(v, T0).countdown).toBe("Molanın bitmesine 02:35 kaldı.");
    expect(kindoraStatus(v, T0).title).toBe("Mola zamanı! Biraz dinlenebilirsin.");
  });

  it("smooths between snapshots but never shows more than the agent reported", () => {
    const r = restricted(155_000).restriction;
    expect(restrictionCountdown(r, T0 + 1_000)?.secs).toBe(154);
    expect(restrictionCountdown(r, T0 + 2_400)?.secs).toBe(153);
    // Saat geri gitti: agent'ın değeri aşılmaz.
    expect(restrictionCountdown(r, T0 - 3_000)?.secs).toBe(155);
    expect(restrictionCountdown(r, T0 - 3_000)?.stale).toBe(false);
  });

  it("stops counting on a stale snapshot instead of predicting the end", () => {
    const v = restricted(155_000);
    const edge = restrictionCountdown(v.restriction, T0 + RESTRICTION_STALE_MS);
    expect(edge).toEqual({ secs: 145, stale: false });
    const late = restrictionCountdown(v.restriction, T0 + 10 * 60_000);
    expect(late).toEqual({ secs: 145, stale: true });
    expect(kindoraStatus(v, T0 + 10 * 60_000)).toMatchObject({
      kind: "BREAK",
      breakSource: "restriction",
      countdown: tr.status.countdownStale,
    });
    // İleri atlamış saat de aynı: durum hâlâ agent'ın söylediği.
    expect(restrictionCountdown(v.restriction, T0 - 60_000)).toEqual({ secs: 155, stale: true });
  });

  it("never declares the break over on its own", () => {
    const v = restricted(3_000);
    expect(kindoraStatus(v, T0 + 2_000).countdown).toBe("Molanın bitmesine 00:01 kaldı.");
    const end = kindoraStatus(v, T0 + 5_000);
    expect(end.kind).toBe("BREAK");
    expect(end.countdown).toBe(tr.status.countdownEnding);
    expect(end.title).toBe(tr.status.title.BREAK);
  });

  it("has no countdown outside RESTRICTED", () => {
    expect(restrictionCountdown(null, T0)).toBeNull();
    expect(restrictionCountdown(restriction(), T0)).toBeNull();
    expect(restrictionCountdown(restriction({ state: "RESTRICTED" }), T0)).toBeNull();
  });

  it("Filiz announces the break even in quiet mode", () => {
    const v = restricted(60_000);
    for (const quiet of [false, true]) {
      expect(filizLine(v, new Set(), quiet)).toMatchObject({
        moment: "restricted",
        pose: "break",
        text: tr.status.title.BREAK,
      });
    }
    expect(filizLine(withState("FREE"), new Set(), false).moment).toBe("normal");
  });

  it("describes the state for diagnostics", () => {
    expect(restrictionDiagText(null)).toBe("Bilgi yok");
    expect(restrictionDiagText(restriction())).toBe("FREE");
    expect(restrictionDiagText(restriction({ state: "DISABLED", detail: "not_enabled" }))).toBe(
      "DISABLED · not_enabled",
    );
  });
});

describe("App — restriction status", () => {
  async function mounted(initial: AgentView) {
    vi.useFakeTimers();
    vi.setSystemTime(T0);
    const f = fakeSource(initial);
    const w = mount(App, { props: { source: f.source, motion: false } });
    await flushPromises();
    const card = () => w.get('[data-testid="status-card"]');
    const kind = () => card().attributes("data-kind");
    const text = (id: string) => w.get(`[data-testid="${id}"]`).text();
    const has = (id: string) => w.find(`[data-testid="${id}"]`).exists();
    const push = async (v: unknown) => {
      f.push(v);
      await flushPromises();
    };
    const tick = async (ms: number) => {
      vi.advanceTimersByTime(ms);
      await flushPromises();
    };
    return { w, f, card, kind, text, has, push, tick };
  }

  it("walks through FREE → RESTRICTED → FREE as the agent reports it", async () => {
    const a = await mounted(withState("FREE"));
    expect(a.kind()).toBe("ALLOWED");
    expect(a.text("status-title")).toBe(tr.status.title.ALLOWED);
    expect(a.text("status-usage")).toBe("Bugün bilgisayarını 25 dakika kullandın.");
    expect(a.text("status-tracking")).toBe("Kindora şu anda kullanımını takip ediyor.");
    expect(a.has("status-countdown")).toBe(false);

    await a.push(restricted(155_000));
    expect(a.kind()).toBe("BREAK");
    expect(a.card().attributes("data-break-source")).toBe("restriction");
    expect(a.text("status-title")).toBe("Mola zamanı! Biraz dinlenebilirsin.");
    expect(a.text("status-countdown")).toBe("Molanın bitmesine 02:35 kaldı.");
    expect(a.w.text()).toContain("Mola zamanı! Biraz dinlenebilirsin.");

    await a.push(withState("FREE"));
    expect(a.kind()).toBe("ALLOWED");
    expect(a.card().attributes("data-break-source")).toBeUndefined();
    expect(a.has("status-countdown")).toBe(false);
    a.w.unmount();
  });

  it("counts down between snapshots and resyncs to each new agent value", async () => {
    const a = await mounted(restricted(155_000));
    expect(a.text("status-countdown")).toBe("Molanın bitmesine 02:35 kaldı.");
    await a.tick(2_000);
    expect(a.text("status-countdown")).toBe("Molanın bitmesine 02:33 kaldı.");
    // Agent'ın yeni değeri yerel tahminden farklı: agent'ınki geçerli.
    await a.push(restricted(170_000, T0 + 2_000));
    expect(a.text("status-countdown")).toBe("Molanın bitmesine 02:50 kaldı.");
    await a.tick(1_000);
    expect(a.text("status-countdown")).toBe("Molanın bitmesine 02:49 kaldı.");
    a.w.unmount();
  });

  it("keeps RESTRICTED when snapshots stop; only the agent ends the break", async () => {
    const a = await mounted(restricted(4_000));
    await a.tick(6_000);
    expect(a.kind()).toBe("BREAK");
    expect(a.text("status-countdown")).toBe(tr.status.countdownEnding);
    await a.tick(60_000);
    expect(a.kind()).toBe("BREAK");
    expect(a.text("status-countdown")).toBe(tr.status.countdownStale);
    await a.push(withState("FREE"));
    expect(a.kind()).toBe("ALLOWED");
    a.w.unmount();
  });

  it("drops usage and the break on disconnect and shows them again after reconnect", async () => {
    const a = await mounted(restricted(155_000));
    await a.push(
      baseView({ link: "disconnected", attempt: 1, retry_in_ms: 500, last_success_ms: T0 }),
    );
    expect(a.kind()).toBe("NO_LINK");
    expect(a.text("status-title")).toBe("Kindora bağlantısı geçici olarak kullanılamıyor.");
    expect(a.has("status-usage")).toBe(false);
    expect(a.has("status-tracking")).toBe(false);
    expect(a.has("status-countdown")).toBe(false);
    expect(a.has("status-facts")).toBe(false);
    expect(a.has("policy")).toBe(false);
    expect(a.w.text()).not.toContain("25 dakika");
    expect(a.w.text()).not.toContain("1 saat 35 dakika");
    expect(a.has("no-connection-banner")).toBe(true);

    await a.push(baseView({ link: "connecting", attempt: 2, last_success_ms: T0 }));
    expect(a.kind()).toBe("NO_LINK");

    // Yeniden bağlanınca agent'ın YENİ değeri gösterilir (eski 02:35 değil).
    await a.push(restricted(40_000, T0));
    expect(a.kind()).toBe("BREAK");
    expect(a.text("status-countdown")).toBe("Molanın bitmesine 00:40 kaldı.");
    expect(a.text("status-usage")).toContain("25 dakika");
    expect(a.has("no-connection-banner")).toBe(false);
    a.w.unmount();
  });

  it("keeps the restriction engine's own state in diagnostics, not on the child's card", async () => {
    const a = await mounted(withState("UNAVAILABLE", "engine_not_ready"));
    expect(a.kind()).toBe("ALLOWED");
    expect(a.text("status-notes")).toBe(tr.status.notes.restrictionUnknown);
    expect(a.text("status-usage")).toContain("25 dakika");
    expect(a.card().text()).not.toContain("engine_not_ready");
    expect(a.text("diag-restriction")).toContain("UNAVAILABLE · engine_not_ready");

    await a.push(withState("DISABLED", "not_enabled"));
    expect(a.kind()).toBe("ALLOWED");
    expect(a.has("status-notes")).toBe(false);
    expect(a.card().text()).not.toContain("not_enabled");
    expect(a.text("diag-restriction")).toContain("DISABLED · not_enabled");
    await a.push(withState("UNSUPPORTED"));
    expect(a.kind()).toBe("ALLOWED");
    expect(a.text("diag-restriction")).toContain("UNSUPPORTED");
    a.w.unmount();
  });

  it("survives malformed payloads without crashing or showing stale data", async () => {
    const a = await mounted(restricted(155_000));
    for (const bad of [
      null,
      42,
      "RESTRICTED",
      [],
      { link: "connected" },
      { ...baseView(), link: 7 },
    ]) {
      await a.push(bad);
      expect(a.has("status-card")).toBe(false);
      expect(a.text("error-banner")).toBe(INVALID_DATA_MESSAGE);
      expect(a.w.text()).not.toContain("02:35");
      expect(a.w.text()).not.toContain("25 dakika");
    }
    // Sonraki geçerli yük ekranı geri getirir.
    await a.push(withState("FREE"));
    expect(a.has("error-banner")).toBe(false);
    expect(a.kind()).toBe("ALLOWED");

    // Bozuk kısıtlama: bağlantı kalır, durum "bilinmiyor" olur — "mola yok" değil.
    await a.push({ ...withState("FREE"), restriction: { state: "RESTRICTED", remaining_ms: -1 } });
    expect(a.kind()).toBe("ALLOWED");
    expect(a.text("status-notes")).toBe(tr.status.notes.restrictionUnknown);
    expect(a.text("diag-restriction")).toContain("UNAVAILABLE · invalid_view");
    expect(a.has("status-countdown")).toBe(false);
    expect(a.text("status-usage")).toContain("25 dakika");

    // Bozuk kullanım süresi: sayı uydurulmaz.
    await a.push({ ...withState("FREE"), screen_time: { today: { active_secs: "çok" } } });
    expect(a.kind()).toBe("UNAVAILABLE");
    expect(a.has("status-usage")).toBe(false);
    expect(a.has("status-facts")).toBe(false);
    expect(a.text("status-tracking")).toBe(tr.status.usageUnavailable);
    a.w.unmount();
  });

  it("offers no control that could change the restriction", async () => {
    const a = await mounted(restricted(155_000));
    expect(a.card().findAll("button, a, input, select, textarea")).toHaveLength(0);
    expect(a.card().text()).toContain(tr.status.readOnly);
    // Kaynağa yalnız "yenile" gider; kart tıklanınca hiçbir şey gönderilmez.
    await a.card().trigger("click");
    expect(a.f.refreshes()).toBe(0);
    a.w.unmount();
  });

  it("never writes usage or restriction data to the console", async () => {
    const spies = (["log", "info", "warn", "error", "debug"] as const).map((m) =>
      vi.spyOn(console, m).mockImplementation(() => undefined),
    );
    const a = await mounted(restricted(155_000));
    await a.push(null);
    await a.push(withState("UNAVAILABLE", "engine_not_ready"));
    await a.tick(3_000);
    for (const s of spies) expect(s).not.toHaveBeenCalled();
    a.w.unmount();
  });
});
