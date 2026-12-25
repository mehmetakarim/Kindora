import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import App from "../App.vue";
import {
  filizLine,
  formatMinuteOfDay,
  kindoraStatus,
  policyBreakCountdown,
  policyDiagText,
  policyVerdict,
  RESTRICTION_STALE_MS,
} from "../agent/presentation";
import type { AgentView, PolicyEvaluation, ScreenTimeStatus } from "../agent/types";
import { sanitizeEvaluation, sanitizeScreenTimeWithPolicy, sanitizeView } from "../agent/validate";
import { tr } from "../i18n/tr";
import {
  baseView,
  connectedView,
  evaluation,
  fakeSource,
  restriction,
  screenTime,
} from "./fixtures";

const T0 = 1_800_000_000_000;

/** Agent yanıtı: kullanım süresi + onunla tutarlı değerlendirme. */
function status(
  e: Partial<PolicyEvaluation> = {},
  st: Partial<ScreenTimeStatus> = {},
): ScreenTimeStatus {
  const base = screenTime({ computed_at_ms: T0, ...st });
  return {
    ...base,
    evaluation: evaluation({
      limit_secs: base.daily_limit_secs,
      used_secs: base.today.active_secs,
      remaining_secs: base.remaining_secs,
      ...e,
    }),
  };
}
function view(st: ScreenTimeStatus, extra: Partial<AgentView> = {}): AgentView {
  return connectedView({
    screen_time: st,
    restriction: restriction({ state: "DISABLED", detail: "not_enabled", computed_at_ms: T0 }),
    ...extra,
  });
}

const limitReached = () =>
  status(
    { verdict: "DAILY_LIMIT_REACHED", usage_allowed: false, usable_now_secs: 0 },
    {
      limit_reached: true,
      remaining_secs: 0,
      today: { ...screenTime().today, active_secs: 7300 },
    },
  );
const breakTime = (left = 240) =>
  status(
    { verdict: "BREAK_TIME", usage_allowed: false, usable_now_secs: 0 },
    { break_phase: "BREAK_DUE", next_break_in_secs: undefined, break_remaining_secs: left },
  );
const outside = (e: Partial<PolicyEvaluation> = {}) =>
  status({
    verdict: "OUTSIDE_ALLOWED_HOURS",
    usage_allowed: false,
    usable_now_secs: 0,
    local_minute: 15 * 60,
    allowed_windows: [[960, 1200]],
    next_window_in_secs: 3600,
    next_window_start_min: 960,
    ...e,
  });

beforeEach(() => {
  window.localStorage.clear();
});
afterEach(() => {
  vi.useRealTimers();
  window.localStorage.clear();
});

describe("policy verdict on the status card", () => {
  it("shows that usage is allowed, with remaining time, next break and hours", () => {
    const s = kindoraStatus(
      view(
        status({
          allowed_windows: [
            [420, 480],
            [960, 1200],
          ],
          window_ends_in_secs: 10_800,
        }),
      ),
      T0,
    );
    expect(s).toMatchObject({
      kind: "ALLOWED",
      tone: "success",
      chip: "Kullanabilirsin",
      title: "Her şey yolunda!",
      text: "Şu anda bilgisayarı kullanabilirsin.",
      countdown: null,
      breakSource: null,
      notes: [],
      low: false,
    });
    expect(s.usage).toBe("Bugün bilgisayarını 25 dakika kullandın.");
    expect(s.ratio).toBeCloseTo(1500 / 7200);
    expect(s.facts).toEqual([
      {
        id: "remaining",
        label: "Bugün kalan hakkın",
        value: "1 saat 35 dakika",
        hint: "Günlük hakkın: 2 saat (hafta içi)",
      },
      {
        id: "next-break",
        label: "Sıradaki mola",
        value: "20 dakika kullanım sonra",
        hint: "Her 30 dakika kullanımda 5 dakika mola.",
      },
      { id: "hours", label: "Bugünkü bilgisayar saatlerin", value: "07:00–08:00, 16:00–20:00" },
    ]);
  });

  it("names the weekend rule and the absence of an hours rule", () => {
    const s = kindoraStatus(view(status({ day_kind: "WEEKEND", weekday: 6 })), T0);
    expect(s.facts[0]?.hint).toBe("Günlük hakkın: 2 saat (hafta sonu)");
    expect(s.facts[2]?.value).toBe("Bugün saat sınırı yok");
  });

  it("says the daily time is used up without alarming the child", () => {
    const s = kindoraStatus(view(limitReached()), T0);
    expect(s).toMatchObject({
      kind: "LIMIT_REACHED",
      tone: "neutral",
      chip: "Süre doldu",
      title: "Bugünkü bilgisayar süren doldu.",
      countdown: null,
      ratio: 1,
      low: true,
    });
    expect(s.text).toContain("Yarın yeni süren olacak");
    expect(s.facts[0]?.value).toBe("Süren doldu");
  });

  it("shows the policy break with the agent's countdown", () => {
    const v = view(breakTime(240));
    const s = kindoraStatus(v, T0);
    expect(s).toMatchObject({
      kind: "BREAK",
      breakSource: "policy",
      tone: "neutral",
      title: "Mola zamanı! Biraz dinlenebilirsin.",
      text: tr.status.breakReminder,
      countdown: "Molanın bitmesine 04:00 kaldı.",
    });
    expect(s.facts[1]?.value).toBe("Şimdi");
    // İki anlık görüntü arasında yumuşatılır, agent'ın değeri aşılmaz, eskiyince durur.
    expect(policyBreakCountdown(v.screen_time, T0 + 2_000)).toEqual({ secs: 238, stale: false });
    expect(policyBreakCountdown(v.screen_time, T0 - 5_000)).toEqual({ secs: 240, stale: false });
    expect(policyBreakCountdown(v.screen_time, T0 + RESTRICTION_STALE_MS + 1)).toEqual({
      secs: 230,
      stale: true,
    });
    expect(kindoraStatus(v, T0 + 10 * 60_000)).toMatchObject({
      kind: "BREAK",
      countdown: tr.status.countdownStale,
    });
    expect(policyBreakCountdown(screenTime(), T0)).toBeNull();
    expect(policyBreakCountdown(null, T0)).toBeNull();
  });

  it("an applied restriction wins over every policy verdict and uses its own countdown", () => {
    const r = restriction({ state: "RESTRICTED", remaining_ms: 90_000, computed_at_ms: T0 });
    for (const st of [status(), limitReached(), breakTime(240), outside()]) {
      const s = kindoraStatus(view(st, { restriction: r }), T0);
      expect(s).toMatchObject({
        kind: "BREAK",
        breakSource: "restriction",
        text: "",
        countdown: "Molanın bitmesine 01:30 kaldı.",
      });
      // Kalan hak ve saatler aynı kartta, aynı kaynaktan kalır.
      expect(s.facts.map((f) => f.id)).toEqual(["remaining", "next-break", "hours"]);
    }
  });

  it("tells when the computer time starts if it is outside the allowed hours", () => {
    const s = kindoraStatus(view(outside()), T0);
    expect(s).toMatchObject({
      kind: "OUTSIDE_HOURS",
      tone: "neutral",
      chip: "Bilgisayar saati dışı",
      title: "Şu an bilgisayar saati değil.",
      text: "Bilgisayar saatin bugün 16:00'de başlıyor.",
      countdown: null,
    });
    expect(s.facts[2]?.value).toBe("16:00–20:00");

    const text = (e: Partial<PolicyEvaluation>) => kindoraStatus(view(outside(e)), T0).text;
    // Akşam, aralık bitti: yarın.
    expect(
      text({ local_minute: 21 * 60, next_window_in_secs: 11 * 3600, next_window_start_min: 480 }),
    ).toBe("Bilgisayar saatin yarın 08:00'de başlıyor.");
    // Gece yarısı açılıyor: bugün değil, yarın.
    expect(
      text({ local_minute: 23 * 60, next_window_in_secs: 3600, next_window_start_min: 0 }),
    ).toBe("Bilgisayar saatin yarın 00:00'de başlıyor.");
    expect(
      text({ local_minute: 12 * 60, next_window_in_secs: 3 * 86_400, next_window_start_min: 600 }),
    ).toBe("Bilgisayar saatin başka bir gün başlıyor.");
    expect(
      text({
        allowed_windows: [],
        next_window_in_secs: undefined,
        next_window_start_min: undefined,
      }),
    ).toBe("Bu hafta için bilgisayar saati belirlenmemiş.");
    expect(kindoraStatus(view(outside({ allowed_windows: [] })), T0).facts[2]?.value).toBe(
      "Bugün bilgisayar saati yok",
    );
  });

  it("flags results the agent itself marked as uncertain", () => {
    const s = kindoraStatus(view(status({ degraded: ["CLOCK_ADJUSTED"] })), T0);
    expect(s.kind).toBe("ALLOWED");
    expect(s.notes).toEqual([tr.status.notes.degraded]);
    expect(policyDiagText(status({ degraded: ["CLOCK_ADJUSTED"] }), undefined)).toBe(
      `ALLOWED · ${tr.diag.displayOnly} · CLOCK_ADJUSTED`,
    );
  });

  it("derives the result from the agent's own fields when an old agent sends no evaluation", () => {
    const old = (st: Partial<ScreenTimeStatus>) => view(screenTime({ computed_at_ms: T0, ...st }));
    expect(policyVerdict(old({}))).toBe("ALLOWED");
    expect(policyVerdict(old({ limit_reached: true, remaining_secs: 0 }))).toBe(
      "DAILY_LIMIT_REACHED",
    );
    expect(policyVerdict(old({ break_phase: "BREAK_DUE", break_remaining_secs: 60 }))).toBe(
      "BREAK_TIME",
    );
    const s = kindoraStatus(old({}), T0);
    expect(s.kind).toBe("ALLOWED");
    // Saat bilgisi yok: uydurulmaz.
    expect(s.facts.map((f) => f.id)).toEqual(["remaining", "next-break"]);
    expect(s.facts[0]?.hint).toBe("Günlük hakkın: 2 saat");
    expect(policyDiagText(old({}).screen_time, undefined)).toBe(tr.diag.policyMissing);
  });

  it("does not show a verdict it could not validate", () => {
    const v = view(screenTime({ computed_at_ms: T0 }), { policy_problem: "evaluation_mismatch" });
    expect(policyVerdict(v)).toBeNull();
    const s = kindoraStatus(v, T0);
    expect(s).toMatchObject({ kind: "UNAVAILABLE", tone: "warning", countdown: null });
    expect(s.notes).toEqual([tr.status.notes.policyProblem]);
    // Kullanım süresi agent verisidir ve gösterilmeye devam eder.
    expect(s.usage).toContain("25 dakika");
    expect(policyDiagText(v.screen_time, v.policy_problem)).toBe(
      "Doğrulanamadı · evaluation_mismatch",
    );
  });

  it("Filiz mentions the hours rule even in quiet mode and stays calm otherwise", () => {
    for (const quiet of [false, true]) {
      expect(filizLine(view(outside()), new Set(), quiet)).toMatchObject({
        moment: "outsideHours",
        pose: "idle",
        text: tr.filiz.outsideHours,
      });
    }
    expect(filizLine(view(status()), new Set(), false).moment).toBe("normal");
  });

  it("formats minutes of the day", () => {
    expect(formatMinuteOfDay(0)).toBe("00:00");
    expect(formatMinuteOfDay(450)).toBe("07:30");
    expect(formatMinuteOfDay(1440)).toBe("24:00");
    expect(formatMinuteOfDay(99_999)).toBe("24:00");
    expect(formatMinuteOfDay(-5)).toBe("00:00");
  });
});

describe("policy evaluation validation", () => {
  it("accepts every consistent verdict and copies only known fields", () => {
    for (const st of [status(), limitReached(), breakTime(), outside()]) {
      const r = sanitizeScreenTimeWithPolicy(st);
      expect(r.problem).toBeUndefined();
      expect(r.status?.evaluation).toEqual(st.evaluation);
    }
    const extra = { ...evaluation(), unlock: true, enforcement: "DISPLAY_ONLY" };
    const clean = sanitizeEvaluation(extra);
    expect(clean).toEqual(evaluation());
    expect(clean).not.toHaveProperty("unlock");
  });

  it("rejects inconsistent or malformed evaluations with a code", () => {
    const e = evaluation();
    const bad: [unknown, string][] = [
      [null, "evaluation_shape"],
      ["ALLOWED", "evaluation_shape"],
      [{ ...e, version: 2 }, "evaluation_version"],
      [{ ...e, verdict: "UNLOCKED" }, "evaluation_verdict"],
      [{ ...e, usage_allowed: false }, "evaluation_allowed_mismatch"],
      [{ ...e, verdict: "DAILY_LIMIT_REACHED" }, "evaluation_allowed_mismatch"],
      [{ ...e, enforcement: "ENFORCED" }, "evaluation_enforcement"],
      [{ ...e, weekday: 0 }, "evaluation_weekday"],
      [{ ...e, weekday: 8 }, "evaluation_weekday"],
      [{ ...e, day_kind: "WEEKEND" }, "evaluation_day_kind"],
      [{ ...e, local_minute: 1440 }, "evaluation_minute"],
      [{ ...e, local_minute: 3.5 }, "evaluation_minute"],
      [{ ...e, limit_secs: 90_000 }, "evaluation_limit"],
      [{ ...e, remaining_secs: 9999 }, "evaluation_limit"],
      [{ ...e, used_secs: -1 }, "evaluation_limit"],
      [{ ...e, allowed_windows: "16:00-20:00" }, "evaluation_windows"],
      [{ ...e, allowed_windows: [[600, 500]] }, "evaluation_windows"],
      [{ ...e, allowed_windows: [[0, 1441]] }, "evaluation_windows"],
      [
        {
          ...e,
          allowed_windows: [
            [0, 100],
            [50, 200],
          ],
        },
        "evaluation_windows",
      ],
      [{ ...e, allowed_windows: [[1, 2, 3]] }, "evaluation_windows"],
      [
        {
          ...e,
          allowed_windows: [
            [0, 1],
            [2, 3],
            [4, 5],
            [6, 7],
            [8, 9],
          ],
        },
        "evaluation_windows",
      ],
      [{ ...e, next_window_in_secs: 60 }, "evaluation_window_fields"],
      [{ ...e, window_ends_in_secs: "soon" }, "evaluation_window_fields"],
      [{ ...e, next_window_start_min: 1440 }, "evaluation_next_window"],
      [{ ...e, usable_now_secs: 0 }, "evaluation_usable"],
      [{ ...e, degraded: ["<script>"] }, "evaluation_degraded"],
      [{ ...e, degraded: Array(9).fill("CLOCK_ADJUSTED") }, "evaluation_degraded"],
      [{ ...outside().evaluation, window_ends_in_secs: 5 }, "evaluation_window_fields"],
      [
        { ...limitReached().evaluation, remaining_secs: 0, limit_secs: 7200, used_secs: 7200 },
        "evaluation_usable_ok",
      ],
    ];
    for (const [raw, code] of bad) {
      const r = sanitizeEvaluation(raw);
      if (code === "evaluation_usable_ok") expect(typeof r).toBe("object");
      else expect(r, JSON.stringify(raw)).toBe(code);
    }
  });

  it("withholds an evaluation that contradicts the rest of the status", () => {
    const st = status();
    for (const broken of [
      { ...st, remaining_secs: 5000 },
      { ...st, daily_limit_secs: 3600, remaining_secs: 5700 },
      { ...st, today: { ...st.today, active_secs: 10 } },
    ]) {
      const r = sanitizeScreenTimeWithPolicy(broken);
      expect(r.problem).toBe("evaluation_mismatch");
      expect(r.status).not.toBeNull();
      expect(r.status).not.toHaveProperty("evaluation");
    }
  });

  it("carries the problem into the view and clears it without a connection", () => {
    const bad = view({ ...status(), evaluation: { ...evaluation(), weekday: 9 } });
    const v = sanitizeView(bad, T0);
    expect(v?.policy_problem).toBe("evaluation_weekday");
    expect(v?.screen_time).not.toHaveProperty("evaluation");
    expect(v?.screen_time?.today.active_secs).toBe(1500);

    // Rust katmanının bildirdiği hata da taşınır; biçimi bozuksa yok sayılır.
    const fromRust = { ...view(screenTime()), policy_problem: "evaluation_mismatch" };
    expect(sanitizeView(fromRust, T0)?.policy_problem).toBe("evaluation_mismatch");
    expect(sanitizeView({ ...fromRust, policy_problem: "<b>x</b>" }, T0)).not.toHaveProperty(
      "policy_problem",
    );
    const offline = {
      ...baseView({ link: "disconnected", attempt: 1 }),
      screen_time: status(),
      policy_problem: "evaluation_mismatch",
    };
    const off = sanitizeView(offline, T0);
    expect(off?.screen_time).toBeNull();
    expect(off).not.toHaveProperty("policy_problem");
  });
});

describe("App — one consistent card", () => {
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
    return { w, f, card, kind, text, has, push };
  }

  it("follows the agent through allowed → break → allowed → limit → outside hours", async () => {
    const a = await mounted(view(status()));
    expect(a.kind()).toBe("ALLOWED");
    expect(a.text("status-chip")).toBe("Kullanabilirsin");
    expect(a.text("fact-remaining")).toBe("1 saat 35 dakika");
    expect(a.text("fact-next-break")).toBe("20 dakika kullanım sonra");
    expect(a.text("fact-hours")).toBe("Bugün saat sınırı yok");
    expect(a.has("status-countdown")).toBe(false);
    expect(a.has("status-notes")).toBe(false);

    await a.push(view(breakTime(240)));
    expect(a.kind()).toBe("BREAK");
    expect(a.card().attributes("data-break-source")).toBe("policy");
    expect(a.text("status-countdown")).toBe("Molanın bitmesine 04:00 kaldı.");
    expect(a.text("fact-next-break")).toBe("Şimdi");

    // Mola bitti: agent'ın yeni kalan hakkı ve yeni mola aralığı gösterilir.
    await a.push(
      view(
        status(
          { usable_now_secs: 1800 },
          { break_phase: "BREAK_COMPLETE", next_break_in_secs: 1800 },
        ),
      ),
    );
    expect(a.kind()).toBe("ALLOWED");
    expect(a.has("status-countdown")).toBe(false);
    expect(a.text("fact-next-break")).toBe("30 dakika kullanım sonra");

    await a.push(view(limitReached()));
    expect(a.kind()).toBe("LIMIT_REACHED");
    expect(a.text("status-title")).toBe("Bugünkü bilgisayar süren doldu.");
    expect(a.text("fact-remaining")).toBe("Süren doldu");

    await a.push(view(outside()));
    expect(a.kind()).toBe("OUTSIDE_HOURS");
    expect(a.text("status-text")).toBe("Bilgisayar saatin bugün 16:00'de başlıyor.");
    expect(a.text("fact-hours")).toBe("16:00–20:00");
    expect(a.text("filiz-bubble")).toBe(tr.filiz.outsideHours);
    a.w.unmount();
  });

  it("shows each figure once, from one source", async () => {
    const a = await mounted(view(status()));
    expect(a.w.findAll('[data-testid="status-card"]')).toHaveLength(1);
    const home = a.w.get('[data-testid="home"]').text();
    // Kalan hak ve sıradaki mola ana görünümde yalnız birer kez geçer.
    expect(home.split("1 saat 35 dakika")).toHaveLength(2);
    expect(home.split("kullanım sonra")).toHaveLength(2);
    expect(a.text("diag-policy-verdict")).toBe(`ALLOWED · ${tr.diag.displayOnly}`);
    a.w.unmount();
  });

  it("offers no way to change the rules or lift a break", async () => {
    for (const st of [status(), breakTime(), limitReached(), outside()]) {
      const a = await mounted(view(st));
      expect(a.card().findAll("button, a, input, select, textarea")).toHaveLength(0);
      expect(a.card().text()).toContain(tr.status.readOnly);
      await a.card().trigger("click");
      expect(a.f.refreshes()).toBe(0);
      a.w.unmount();
      vi.useRealTimers();
    }
  });

  it("keeps working when the evaluation is malformed and recovers with the next reply", async () => {
    const a = await mounted(view(status()));
    await a.push(
      view({
        ...status(),
        evaluation: { ...evaluation(), verdict: "FREE_FOREVER" },
      } as unknown as ScreenTimeStatus),
    );
    expect(a.kind()).toBe("UNAVAILABLE");
    expect(a.text("status-notes")).toBe(tr.status.notes.policyProblem);
    expect(a.text("status-usage")).toContain("25 dakika");
    expect(a.has("fact-hours")).toBe(false);
    expect(a.text("diag-policy-verdict")).toBe("Doğrulanamadı · evaluation_verdict");
    expect(a.has("error-banner")).toBe(false);

    await a.push(view(outside()));
    expect(a.kind()).toBe("OUTSIDE_HOURS");
    expect(a.has("status-notes")).toBe(false);
    a.w.unmount();
  });

  it("drops the policy result with the connection and shows the agent's new one after reconnect", async () => {
    const a = await mounted(view(limitReached()));
    await a.push(
      baseView({ link: "disconnected", attempt: 1, retry_in_ms: 500, last_success_ms: T0 }),
    );
    expect(a.kind()).toBe("NO_LINK");
    expect(a.has("status-facts")).toBe(false);
    expect(a.w.get('[data-testid="home"]').text()).not.toContain("Süren doldu");
    await a.push(view(status()));
    expect(a.kind()).toBe("ALLOWED");
    expect(a.text("fact-remaining")).toBe("1 saat 35 dakika");
    a.w.unmount();
  });

  it("never writes policy data to the console", async () => {
    const spies = (["log", "info", "warn", "error", "debug"] as const).map((m) =>
      vi.spyOn(console, m).mockImplementation(() => undefined),
    );
    const a = await mounted(view(outside()));
    await a.push(view({ ...status(), evaluation: { nope: true } } as unknown as ScreenTimeStatus));
    await a.push(view(limitReached()));
    for (const s of spies) expect(s).not.toHaveBeenCalled();
    a.w.unmount();
  });
});
