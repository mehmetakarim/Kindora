import { flushPromises, mount } from "@vue/test-utils";
import { afterEach, describe, expect, it, vi } from "vitest";
import App from "../App.vue";
import ParentApp from "../ParentApp.vue";
import { resolveAppMode } from "../appMode";
import { trParent } from "../i18n/trParent";
import { createDemoParentSource, DEMO_RULES } from "../parent/demoSource";
import {
  DAYS,
  draftToRules,
  formatMinutesLong,
  minuteLabel,
  rulesKey,
  rulesToDraft,
} from "../parent/model";
import {
  errorText,
  historyRows,
  overviewFacts,
  policySummary,
  previewFacts,
  saveMessage,
  weekRows,
} from "../parent/present";
import type {
  ParentSource,
  PolicyAdminStatus,
  PolicyChange,
  PolicyPreview,
  PolicyRules,
} from "../parent/types";
import { PREVIEW_DEBOUNCE_MS, SAVE_POLL_MS, SAVE_WAIT_MS } from "../parent/useParentPolicy";
import { sanitizePreview, sanitizeRules, sanitizeStatus } from "../parent/validate";
import { connectedView, evaluation, fakeSource, screenTime } from "./fixtures";

const T0 = 1_800_000_000_000;

/** Örnek ebeveyn kuralları (yalnız test verisi). */
const RULES: PolicyRules = {
  daily_limit_secs: 7200,
  weekday_limit_secs: 7200,
  weekend_limit_secs: 10_800,
  allowed_hours: { weekday: [["16:00", "20:00"]], weekend: [["10:00", "21:00"]] },
  break_interval_secs: 2700,
  break_duration_secs: 600,
  first_warning_secs: 300,
  final_warning_secs: 60,
  idle_threshold_secs: 300,
};

const MANAGED = {
  schema_version: 1,
  policy_id: "0123456789abcdef0123456789abcdef",
  revision: 3,
  updated_at_ms: T0 - 60_000,
  updated_by: "DEV_ADMIN_FILE",
};

function status(over: Partial<PolicyAdminStatus> = {}): PolicyAdminStatus {
  return {
    snapshot_version: 1,
    write_gate: "DEV_ADMIN_FILE",
    source: "PARENT_LOCAL",
    policy_status: "OK",
    base_revision: 3,
    managed: {
      schema_version: 1,
      policy_id: "0123456789abcdef0123456789abcdef",
      revision: 3,
      updated_at_ms: T0 - 60_000,
      updated_by: "DEV_ADMIN_FILE",
    },
    rules: RULES,
    history: [],
    computed_at_ms: T0,
    ...over,
  };
}

function okPreview(over: Partial<PolicyPreview> = {}): PolicyPreview {
  return {
    valid: true,
    computed_at_ms: T0,
    next_break_in_secs: 1500,
    evaluation: evaluation({
      allowed_windows: [[960, 1200]],
      window_ends_in_secs: 10_800,
    }),
    week: [
      ...Array.from({ length: 5 }, () => ({
        limit_secs: 7200,
        windows: [[960, 1200]] as [number, number][],
      })),
      { limit_secs: 10_800, windows: [[600, 1260]] },
      { limit_secs: 10_800, windows: [[600, 1260]] },
    ],
    ...over,
  };
}

const change = (over: Partial<PolicyChange>): PolicyChange => ({
  at_ms: T0,
  request_id: 1,
  outcome: "APPLIED",
  from_revision: 3,
  to_revision: 4,
  authority: "DEV_ADMIN_FILE",
  ...over,
});

/** Agent'ın yerine geçen kaynak: test durumu, önizlemeyi ve kayıt sonucunu belirler. */
function fake(initial: PolicyAdminStatus = status()) {
  const state = {
    status: initial,
    preview: okPreview as (rules: PolicyRules) => PolicyPreview | Promise<PolicyPreview>,
    /** Kaydetme çağrısında agent'ın yapacağı; `null`: agent yanıt vermez. */
    onSave: null as ((id: number, base: number, rules: PolicyRules) => void) | null,
    saveError: null as string | null,
    loadError: null as string | null,
    loads: 0,
    previews: [] as PolicyRules[],
    saves: [] as { base: number; rules: PolicyRules }[],
    nextId: 9000,
  };
  const source: ParentSource = {
    kind: "tauri",
    load: () => {
      state.loads += 1;
      return state.loadError === null
        ? Promise.resolve(state.status)
        : Promise.reject(new Error(state.loadError));
    },
    preview: (rules) => {
      state.previews.push(rules);
      return Promise.resolve(state.preview(rules));
    },
    save: (base, rules) => {
      state.saves.push({ base, rules });
      if (state.saveError !== null) return Promise.reject(new Error(state.saveError));
      state.nextId += 1;
      state.onSave?.(state.nextId, base, rules);
      return Promise.resolve({ request_id: state.nextId });
    },
  };
  return { source, state };
}

async function mounted(f = fake()) {
  vi.useFakeTimers();
  vi.setSystemTime(T0);
  const w = mount(ParentApp, { props: { source: f.source }, attachTo: document.body });
  await flushPromises();
  const get = (id: string) => w.get(`[data-testid="${id}"]`);
  const has = (id: string) => w.find(`[data-testid="${id}"]`).exists();
  const text = (id: string) => get(id).text();
  const tick = async (ms: number) => {
    await vi.advanceTimersByTimeAsync(ms);
    await flushPromises();
  };
  /** Bir alanı değiştirir ve önizlemenin gelmesini bekler. */
  const edit = async (id: string, value: string | boolean) => {
    await get(id).setValue(value);
    await tick(PREVIEW_DEBOUNCE_MS + 10);
  };
  return { w, f, get, has, text, tick, edit };
}

afterEach(() => {
  vi.useRealTimers();
  document.body.innerHTML = "";
});

describe("parent draft model", () => {
  it("maps rules to the form and back without changing their meaning", () => {
    const d = rulesToDraft(RULES);
    expect(d).toMatchObject({
      weekdayLimitMin: 120,
      weekendLimitMin: 180,
      weekdayHoursOn: true,
      weekdayHours: [{ start: "16:00", end: "20:00" }],
      weekendHours: [{ start: "10:00", end: "21:00" }],
      breakEveryMin: 45,
      breakLengthMin: 10,
    });
    expect(d.days.mon).toEqual({
      customLimit: false,
      limitMin: 120,
      hoursMode: "inherit",
      hours: [],
    });
    expect(d.days.sat.limitMin).toBe(180);
    expect(rulesKey(draftToRules(d))).toBe(rulesKey(RULES));
    // Aynı kurallar farklı anahtar sırasıyla aynı sayılır.
    const shuffled = Object.fromEntries(Object.entries(RULES).reverse()) as unknown as PolicyRules;
    expect(rulesKey(shuffled)).toBe(rulesKey(RULES));
  });

  it("keeps per-day rules, a day without computer time and the absence of an hours rule", () => {
    const rules: PolicyRules = {
      ...RULES,
      allowed_hours: undefined,
      schedule: {
        wed: { limit_secs: 3600 },
        sun: { allowed_hours: [] },
        fri: {
          allowed_hours: [
            ["07:00", "08:00"],
            ["16:00", "22:00"],
          ],
        },
      },
    };
    const d = rulesToDraft(rules);
    expect(d.weekdayHoursOn).toBe(false);
    expect(d.days.wed).toMatchObject({ customLimit: true, limitMin: 60, hoursMode: "inherit" });
    expect(d.days.sun.hoursMode).toBe("none");
    expect(d.days.fri).toMatchObject({ customLimit: false, hoursMode: "custom" });
    expect(d.days.fri.hours).toHaveLength(2);
    const back = draftToRules(d);
    expect(back.allowed_hours).toBeUndefined();
    expect(back.schedule).toEqual(rules.schedule);
    // Hafta içi sınır açık ama aralık yok: "bu günlerde izin yok" olarak gider.
    d.weekdayHoursOn = true;
    expect(draftToRules(d).allowed_hours).toEqual({ weekday: [] });
  });

  it("fits the warnings into a short break interval and passes bad input on untouched", () => {
    const d = rulesToDraft(RULES);
    d.breakEveryMin = 5;
    const r = draftToRules(d);
    expect(r.break_interval_secs).toBe(300);
    expect(r.final_warning_secs).toBeLessThan(r.first_warning_secs);
    expect(r.first_warning_secs).toBeLessThan(r.break_interval_secs);
    // Sınır dışı değerler "düzeltilmez": doğrulama agent'ındır.
    d.weekendLimitMin = 0;
    d.breakLengthMin = 999;
    d.weekdayHours = [{ start: "20:00", end: "16:00" }];
    const bad = draftToRules(d);
    expect(bad.weekend_limit_secs).toBe(0);
    expect(bad.break_duration_secs).toBe(59_940);
    expect(bad.allowed_hours?.weekday).toEqual([["20:00", "16:00"]]);
  });

  it("formats durations and minutes of the day", () => {
    expect(formatMinutesLong(120)).toBe("2 saat");
    expect(formatMinutesLong(45)).toBe("45 dakika");
    expect(formatMinutesLong(90)).toBe("1 saat 30 dakika");
    expect(minuteLabel(960)).toBe("16:00");
    expect(minuteLabel(1440)).toBe("24:00");
    expect(DAYS).toHaveLength(7);
  });
});

describe("parent presentation", () => {
  it("summarises the policy in plain sentences", () => {
    expect(policySummary(RULES)).toEqual([
      "Günlük süre: hafta içi 2 saat, hafta sonu 3 saat.",
      "Mola: her 45 dakika kullanımda 10 dakika.",
      "İzinli saatler: hafta içi 16:00–20:00; hafta sonu 10:00–21:00.",
    ]);
    const custom = policySummary({
      ...RULES,
      allowed_hours: undefined,
      schedule: { wed: { limit_secs: 3600 }, sun: { allowed_hours: [] } },
    });
    expect(custom[2]).toBe("İzinli saat sınırı yok.");
    expect(custom[3]).toBe("Güne özel kural: Çarşamba, Pazar.");
  });

  it("shows the agent's preview: remaining time, limit, next break and hours", () => {
    const facts = previewFacts(okPreview());
    expect(facts.map((f) => f.id)).toEqual(["remaining", "limit-ends", "next-break", "hours"]);
    expect(facts[0]).toMatchObject({
      value: "1 saat 35 dakika",
      hint: "Bugünün limiti 2 saat",
    });
    expect(facts[1]?.value).toBe("Kesintisiz kullanımda 1 saat 35 dakika sonra");
    expect(facts[2]?.value).toBe("25 dakika kullanım sonra");
    expect(facts[3]?.value).toBe("Şu an izinli; 3 saat sonra izinli saat biter");

    const outside = previewFacts(
      okPreview({
        next_break_in_secs: 2700,
        evaluation: evaluation({
          verdict: "OUTSIDE_ALLOWED_HOURS",
          usage_allowed: false,
          usable_now_secs: 0,
          allowed_windows: [[960, 1200]],
          next_window_in_secs: 3600,
          next_window_start_min: 960,
        }),
      }),
    );
    expect(outside[3]?.value).toBe("Şu an izinli saat dışında");
    expect(outside[3]?.hint).toContain("Sonraki izinli saat 16:00'de başlar");
    expect(outside[3]?.hint).toContain("kullanım engellenmez");

    const reached = previewFacts(
      okPreview({
        next_break_in_secs: undefined,
        evaluation: evaluation({
          verdict: "DAILY_LIMIT_REACHED",
          usage_allowed: false,
          usable_now_secs: 0,
          used_secs: 7300,
          remaining_secs: 0,
        }),
      }),
    );
    expect(reached[0]?.value).toBe("Bugün için doldu");
    expect(reached[1]?.value).toBe("Bugün için doldu");
    expect(reached[2]?.value).toBe("Şimdi");
    expect(reached[3]?.value).toBe("Bugün saat sınırı yok");
    expect(previewFacts({ valid: false, error: "bad_time", computed_at_ms: T0 })).toEqual([]);
  });

  it("lists the week exactly as the agent returned it", () => {
    const rows = weekRows(
      okPreview({
        week: [
          { limit_secs: 7200 },
          { limit_secs: 3600, windows: [] },
          {
            limit_secs: 7200,
            windows: [
              [420, 480],
              [960, 1440],
            ],
          },
          { limit_secs: 7200 },
          { limit_secs: 7200 },
          { limit_secs: 10_800 },
          { limit_secs: 10_800 },
        ],
      }),
    );
    expect(rows[0]).toEqual({ day: "Pazartesi", limit: "2 saat", hours: "gün boyu" });
    expect(rows[1]).toEqual({ day: "Salı", limit: "1 saat", hours: "izin yok" });
    expect(rows[2]?.hours).toBe("07:00–08:00, 16:00–24:00");
    expect(rows[6]?.day).toBe("Pazar");
  });

  it("describes the overview, the history and every save state", () => {
    const facts = overviewFacts(status(), okPreview());
    expect(facts.map((f) => f.id)).toEqual(["used", "remaining", "now", "policy"]);
    expect(facts[0]?.value).toBe("25 dakika");
    expect(facts[2]?.value).toBe("Kullanım izinli");
    expect(facts[3]?.value).toContain("Bu panelden kaydedilen kurallar · sürüm 3");
    // Değerlendirme yoksa kullanım rakamı uydurulmaz.
    expect(overviewFacts(status({ source: "DEV_FILE", managed: undefined }), null)).toEqual([
      {
        id: "policy",
        label: "Yürürlükteki kurallar",
        value: "DEV test dosyası (ebeveyn tercihi değil)",
      },
    ]);

    const rows = historyRows([
      change({}),
      change({
        request_id: 2,
        outcome: "REJECTED_INVALID",
        code: "bad_window",
        from_revision: 4,
        to_revision: 4,
      }),
      change({ request_id: 0, outcome: "REJECTED_UNTRUSTED", code: "file_insecure" }),
      change({ outcome: "FAILED_STORE", code: "something_new" }),
    ]);
    expect(rows[0]).toMatchObject({ ok: true, outcome: "Uygulandı" });
    expect(rows[0]?.detail).toBe("sürüm 3 → 4 · DEV kapısı (yönetici yazma izni)");
    expect(rows[1]?.detail).toContain("sürüm 4 (değişmedi)");
    expect(rows[1]?.detail).toContain("başlangıç bitişten önce");
    expect(rows[2]?.outcome).toBe("Reddedildi — güvenilmeyen istek");
    expect(rows[3]?.detail).toContain("something_new");
    expect(new Set(rows.map((r) => r.key)).size).toBe(4);

    expect(saveMessage("ready", null)).toBe("");
    expect(saveMessage("applied", null)).toBe("Yeni kurallar yürürlükte.");
    expect(saveMessage("failed", "write_denied")).toContain("yönetici olarak çalıştırın");
    expect(saveMessage("failed", "write_denied")).toContain("Önceki kurallar yürürlükte.");
    expect(saveMessage("failed", "base_revision_mismatch")).toContain("başka bir yerden değişti");
    expect(saveMessage("unverified", null)).toContain("bilinmiyor");
    expect(errorText("totally_unknown")).toBe("Kindora bu isteği kabul etmedi (totally_unknown).");
  });
});

describe("parent data validation", () => {
  it("accepts well-formed answers and copies only known fields", () => {
    const s = sanitizeStatus({ ...status(), secret: "x", rules: { ...RULES, lock_now: true } });
    expect(s).not.toBeNull();
    expect(s).not.toHaveProperty("secret");
    expect(s?.rules).not.toHaveProperty("lock_now");
    expect(s?.rules).toEqual(RULES);
    expect(sanitizePreview(okPreview())).toEqual(okPreview());
    expect(sanitizeRules(RULES)).toEqual(RULES);
    const invalid = sanitizePreview({
      valid: false,
      error: "bad_window",
      error_detail: "x".repeat(500),
      computed_at_ms: T0,
    });
    expect(invalid?.error_detail).toHaveLength(160);
  });

  it("rejects malformed status, rules and preview answers", () => {
    const bad: unknown[] = [
      null,
      "status",
      { ...status(), snapshot_version: 2 },
      { ...status(), write_gate: "OPEN" },
      { ...status(), source: "CLOUD" },
      { ...status(), base_revision: -1 },
      { ...status(), rules: { ...RULES, daily_limit_secs: "çok" } },
      { ...status(), rules: { ...RULES, allowed_hours: { weekday: [["16:00"]] } } },
      { ...status(), rules: { ...RULES, allowed_hours: { weekday: [["4pm", "8pm"]] } } },
      { ...status(), rules: { ...RULES, schedule: { funday: {} } } },
      { ...status(), history: [{ outcome: "APPLIED" }] },
      { ...status(), history: Array.from({ length: 6 }, () => change({})) },
      { ...status(), last_request: change({ outcome: "MAYBE" as never }) },
      { ...status(), last_request: change({ code: "<script>" }) },
      // Yönetilen kaydın sürümü taban sürümle çelişiyor.
      { ...status(), base_revision: 9 },
      { ...status(), managed: { ...status().managed, policy_id: "../../etc" } },
    ];
    for (const raw of bad) expect(sanitizeStatus(raw), JSON.stringify(raw)).toBeNull();

    const badPreviews: unknown[] = [
      null,
      { valid: "yes", computed_at_ms: T0 },
      { valid: false, computed_at_ms: T0 },
      { valid: false, error: "<b>", computed_at_ms: T0 },
      { valid: true, computed_at_ms: T0 },
      { ...okPreview(), evaluation: { ...evaluation(), verdict: "FINE" } },
      { ...okPreview(), evaluation: { ...evaluation(), usage_allowed: false } },
      { ...okPreview(), week: [{ limit_secs: 1 }] },
      {
        ...okPreview(),
        week: Array.from({ length: 7 }, () => ({ limit_secs: 1, windows: [[9, 3]] })),
      },
    ];
    for (const raw of badPreviews) expect(sanitizePreview(raw), JSON.stringify(raw)).toBeNull();
  });
});

describe("ParentApp — viewing", () => {
  it("shows the overview, the editable rules, the agent's preview and the summary on one page", async () => {
    const a = await mounted();
    expect(a.get("gate-banner").attributes("data-gate")).toBe("DEV_ADMIN_FILE");
    expect(a.text("gate-banner")).toContain("ebeveyn kimlik doğrulaması değildir");
    expect(a.text("overview-used")).toBe("25 dakika");
    expect(a.text("overview-remaining")).toBe("1 saat 35 dakika");
    expect(a.text("overview-now")).toBe("Kullanım izinli");
    expect(a.text("overview")).toContain("bilgisayarı kilitlemez");

    expect((a.get("weekday-limit-h").element as HTMLInputElement).value).toBe("2");
    expect((a.get("weekend-limit-h").element as HTMLInputElement).value).toBe("3");
    expect((a.get("weekday-hours-0-start").element as HTMLInputElement).value).toBe("16:00");
    expect((a.get("weekend-hours-0-end").element as HTMLInputElement).value).toBe("21:00");
    expect((a.get("break-every").element as HTMLInputElement).value).toBe("45");
    expect((a.get("break-length").element as HTMLInputElement).value).toBe("10");
    for (const d of DAYS) expect(a.has(`day-${d}`)).toBe(true);

    expect(a.get("preview").attributes("data-valid")).toBe("true");
    expect(a.text("preview-remaining")).toBe("1 saat 35 dakika");
    expect(a.text("preview-next-break")).toBe("25 dakika kullanım sonra");
    expect(a.text("preview-week")).toContain("Cumartesi");
    expect(a.text("summary")).toContain("hafta içi 2 saat, hafta sonu 3 saat");
    expect(a.has("history-empty")).toBe(true);

    // Değişiklik yokken kaydedilecek bir şey yoktur.
    expect(a.get("save").attributes("disabled")).toBeDefined();
    expect(a.text("save-state")).toContain("Hazır");
    expect(a.text("save-hint")).toBe(trParent.save.unchanged);
    expect(a.f.state.saves).toHaveLength(0);
    a.w.unmount();
  });

  it("is read-only while the write gate is closed and says why", async () => {
    const f = fake(
      status({
        write_gate: "DISABLED",
        gate_detail: "not_enabled",
        source: "BUILTIN_DEFAULT",
        managed: undefined,
        base_revision: 0,
      }),
    );
    const a = await mounted(f);
    expect(a.get("gate-banner").attributes("data-gate")).toBe("DISABLED");
    expect(a.text("gate-banner")).toContain("yalnız görüntülenir");
    expect(a.text("gate-banner")).toContain("ebeveyn kimlik doğrulaması henüz yok");
    const controls = a.get("policy-form").findAll("input, select, button");
    expect(controls.length).toBeGreaterThan(20);
    for (const c of controls) expect(c.attributes("disabled")).toBeDefined();
    expect(a.get("save").attributes("disabled")).toBeDefined();
    expect(a.text("save-hint")).toBe(trParent.save.readOnly);
    // Önizleme yine agent'tan gelir.
    expect(a.get("preview").attributes("data-valid")).toBe("true");
    await a.get("save").trigger("click");
    expect(f.state.saves).toHaveLength(0);
    a.w.unmount();

    const b = await mounted(
      fake(status({ write_gate: "UNAVAILABLE", gate_detail: "policy_store_corrupt" })),
    );
    expect(b.text("gate-banner")).toContain("Kaydetme şu anda kullanılamıyor");
    expect(b.text("gate-banner")).toContain("policy_store_corrupt");
    expect(b.get("save").attributes("disabled")).toBeDefined();
    b.w.unmount();
  });

  it("shows nothing it could not read or validate, and recovers on retry", async () => {
    const f = fake();
    f.state.loadError = "agent_unreachable";
    const a = await mounted(f);
    expect(a.text("load-error")).toContain("Kindora Agent'a ulaşılamıyor");
    expect(a.has("policy-form")).toBe(false);
    expect(a.has("overview")).toBe(false);

    f.state.loadError = null;
    f.state.status = { ...status(), write_gate: "OPEN" } as unknown as PolicyAdminStatus;
    await a.get("reload").trigger("click");
    await flushPromises();
    expect(a.text("load-error")).toContain("beklenmeyen bir yanıt");
    expect(a.has("policy-form")).toBe(false);

    f.state.status = status();
    await a.get("reload").trigger("click");
    await flushPromises();
    expect(a.has("load-error")).toBe(false);
    expect(a.has("policy-form")).toBe(true);
    a.w.unmount();
  });
});

describe("ParentApp — editing and preview", () => {
  it("asks the agent for a preview of each change, debounced, and never evaluates locally", async () => {
    const a = await mounted();
    const before = a.f.state.previews.length;
    await a.get("weekday-limit-h").setValue("1");
    await a.get("weekday-limit-m").setValue("30");
    expect(a.has("preview-working")).toBe(true);
    expect(a.get("save").attributes("disabled")).toBeDefined();
    await a.tick(PREVIEW_DEBOUNCE_MS + 10);
    // İki hızlı değişiklik tek önizleme isteği olur.
    expect(a.f.state.previews).toHaveLength(before + 1);
    const sent = a.f.state.previews[a.f.state.previews.length - 1];
    expect(sent?.weekday_limit_secs).toBe(5400);
    expect(sent?.daily_limit_secs).toBe(5400);
    expect(sent?.weekend_limit_secs).toBe(10_800);
    // Ekrandaki rakamlar agent'ın yanıtıdır (taslaktan hesaplanmaz).
    expect(a.text("preview-remaining")).toBe("1 saat 35 dakika");
    expect(a.get("save").attributes("disabled")).toBeUndefined();
    a.w.unmount();
  });

  it("shows the agent's validation error and blocks saving until it is fixed", async () => {
    const a = await mounted();
    a.f.state.preview = (rules) =>
      rules.break_duration_secs > 3600
        ? { valid: false, error: "break_duration_secs_out_of_range", computed_at_ms: T0 }
        : okPreview();
    await a.edit("break-length", "90");
    expect(a.get("preview").attributes("data-valid")).toBe("false");
    expect(a.text("preview-invalid")).toContain("Mola süresi 1 dakika ile 1 saat arasında olmalı.");
    expect(a.has("preview-remaining")).toBe(false);
    expect(a.get("save").attributes("disabled")).toBeDefined();
    expect(a.text("save-hint")).toBe(trParent.save.fixFirst);

    await a.edit("break-length", "15");
    expect(a.get("preview").attributes("data-valid")).toBe("true");
    expect(a.get("save").attributes("disabled")).toBeUndefined();
    a.w.unmount();
  });

  it("edits allowed hours, a per-day rule and a day without computer time", async () => {
    const a = await mounted();
    await a.get("weekday-hours-add").trigger("click");
    await a.edit("weekday-hours-1-end", "22:00");
    await a.edit("day-wed-custom-limit", true);
    await a.get("day-wed-limit-h").setValue("1");
    await a.edit("day-wed-limit-m", "0");
    await a.edit("day-sun-hours-mode", "none");
    await a.edit("weekend-hours-on", false);
    const sent = a.f.state.previews[a.f.state.previews.length - 1];
    expect(sent?.allowed_hours).toEqual({
      weekday: [
        ["16:00", "20:00"],
        ["20:00", "22:00"],
      ],
    });
    expect(sent?.schedule).toEqual({ wed: { limit_secs: 3600 }, sun: { allowed_hours: [] } });

    await a.get("weekday-hours-0-remove").trigger("click");
    await a.tick(PREVIEW_DEBOUNCE_MS + 10);
    expect(a.f.state.previews[a.f.state.previews.length - 1]?.allowed_hours?.weekday).toEqual([
      ["20:00", "22:00"],
    ]);

    // Geri al: yürürlükteki kurallara döner, kaydedilecek bir şey kalmaz.
    await a.get("reset").trigger("click");
    await a.tick(PREVIEW_DEBOUNCE_MS + 10);
    expect((a.get("weekday-hours-0-start").element as HTMLInputElement).value).toBe("16:00");
    expect(a.has("weekday-hours-1-start")).toBe(false);
    expect(a.get("save").attributes("disabled")).toBeDefined();
    expect(a.f.state.saves).toHaveLength(0);
    a.w.unmount();
  });

  it("offers at most four ranges per day", async () => {
    const a = await mounted();
    for (let i = 0; i < 3; i += 1) await a.get("weekday-hours-add").trigger("click");
    expect(a.has("weekday-hours-3-start")).toBe(true);
    expect(a.has("weekday-hours-add")).toBe(false);
    expect(a.text("weekday-hours")).toContain(trParent.hours.max);
    a.w.unmount();
  });
});

describe("ParentApp — saving", () => {
  /** Agent isteği uygular: yeni sürüm ve geçmiş kaydı. */
  const applies = (f: ReturnType<typeof fake>) => {
    f.state.onSave = (id, base, rules) => {
      const c = change({ request_id: id, from_revision: base, to_revision: base + 1 });
      f.state.status = status({
        base_revision: base + 1,
        managed: { ...MANAGED, revision: base + 1, updated_at_ms: T0 + 1000 },
        rules,
        last_request: c,
        history: [c],
      });
    };
  };

  it("sends the rules with the base revision and shows 'applied' only after the agent confirms", async () => {
    const f = fake();
    const a = await mounted(f);
    await a.edit("weekend-limit-h", "4");
    // Agent henüz yanıtlamadı: uygulanmış gösterilmez.
    await a.get("save").trigger("click");
    await flushPromises();
    expect(f.state.saves).toHaveLength(1);
    expect(f.state.saves[0]?.base).toBe(3);
    expect(f.state.saves[0]?.rules.weekend_limit_secs).toBe(14_400);
    expect(a.text("save-state")).toContain("Cihaz yanıtı bekleniyor");
    expect(a.get("save").attributes("disabled")).toBeDefined();
    expect(a.get("weekend-limit-h").attributes("disabled")).toBeDefined();
    expect(a.text("summary")).toContain("hafta sonu 3 saat");

    // Agent uyguladı.
    const c = change({ request_id: f.state.nextId });
    f.state.status = status({
      base_revision: 4,
      managed: { ...MANAGED, revision: 4 },
      rules: f.state.saves[0]?.rules ?? RULES,
      last_request: c,
      history: [c],
    });
    await a.tick(SAVE_POLL_MS + 10);
    expect(a.text("save-state")).toContain("Uygulandı");
    expect(a.text("save-hint")).toBe("Yeni kurallar yürürlükte.");
    expect(a.text("summary")).toContain("hafta sonu 4 saat");
    expect(a.text("overview-policy")).toContain("sürüm 4");
    expect(a.w.findAll('[data-testid="history-row"]')).toHaveLength(1);
    expect(a.get("save").attributes("disabled")).toBeDefined();
    // Sonraki değişiklik yeni sürüme dayanır.
    applies(f);
    await a.edit("break-length", "15");
    expect(a.text("save-state")).toContain("Hazır");
    await a.get("save").trigger("click");
    await a.tick(SAVE_POLL_MS + 10);
    expect(f.state.saves[1]?.base).toBe(4);
    expect(a.text("overview-policy")).toContain("sürüm 5");
    a.w.unmount();
  });

  it("reports a rejection, keeps the previous rules in force and keeps the draft", async () => {
    const f = fake();
    f.state.onSave = (id) => {
      const c = change({
        request_id: id,
        outcome: "REJECTED_INVALID",
        code: "windows_overlap",
        to_revision: 3,
      });
      f.state.status = status({ last_request: c, history: [c] });
    };
    const a = await mounted(f);
    await a.edit("weekend-limit-h", "5");
    await a.get("save").trigger("click");
    await a.tick(SAVE_POLL_MS + 10);
    expect(a.text("save-state")).toContain("Başarısız");
    expect(a.text("save-hint")).toContain("birbirinin üstüne binmemeli");
    expect(a.text("save-hint")).toContain("Önceki kurallar yürürlükte.");
    expect(a.text("summary")).toContain("hafta sonu 3 saat");
    expect(a.text("overview-policy")).toContain("sürüm 3");
    expect((a.get("weekend-limit-h").element as HTMLInputElement).value).toBe("5");
    expect(a.w.get('[data-testid="history-row"]').text()).toContain("Reddedildi — geçersiz kural");
    a.w.unmount();
  });

  it("handles a concurrent edit: loads the newer rules, keeps the draft, next save uses the new base", async () => {
    const f = fake();
    const others: PolicyRules = { ...RULES, weekday_limit_secs: 3600, daily_limit_secs: 3600 };
    f.state.onSave = (id) => {
      const c = change({
        request_id: id,
        outcome: "REJECTED_CONFLICT",
        code: "base_revision_mismatch",
        from_revision: 4,
        to_revision: 4,
      });
      f.state.status = status({
        base_revision: 4,
        managed: { ...MANAGED, revision: 4 },
        rules: others,
        last_request: c,
        history: [c],
      });
    };
    const a = await mounted(f);
    await a.edit("weekend-limit-h", "5");
    await a.get("save").trigger("click");
    await a.tick(SAVE_POLL_MS + 10);
    expect(a.text("save-state")).toContain("Başarısız");
    expect(a.text("save-hint")).toContain("başka bir yerden değişti");
    // Yürürlükteki (başkasının kaydettiği) kurallar özet ve genel bakışta.
    expect(a.text("summary")).toContain("hafta içi 1 saat");
    expect(a.text("overview-policy")).toContain("sürüm 4");
    // Ebeveynin taslağı duruyor ve yeniden kaydedilebilir; taban sürüm güncel.
    expect((a.get("weekend-limit-h").element as HTMLInputElement).value).toBe("5");
    applies(f);
    await a.edit("weekend-limit-m", "30");
    await a.get("save").trigger("click");
    await a.tick(SAVE_POLL_MS + 10);
    expect(f.state.saves[1]?.base).toBe(4);
    expect(a.text("save-state")).toContain("Uygulandı");
    a.w.unmount();
  });

  it("explains a refused write (panel not elevated) without claiming anything changed", async () => {
    const f = fake();
    f.state.saveError = "write_denied";
    const a = await mounted(f);
    await a.edit("break-every", "30");
    await a.get("save").trigger("click");
    await flushPromises();
    expect(a.text("save-state")).toContain("Başarısız");
    expect(a.text("save-hint")).toContain("Paneli yönetici olarak çalıştırın");
    expect(a.text("summary")).toContain("her 45 dakika");
    expect(a.get("save").attributes("disabled")).toBeUndefined();
    a.w.unmount();
  });

  it("treats a missing answer as 'could not verify', neither success nor failure", async () => {
    const f = fake();
    const a = await mounted(f);
    await a.edit("break-every", "30");
    await a.get("save").trigger("click");
    await flushPromises();
    await a.tick(SAVE_WAIT_MS / 2);
    expect(a.text("save-state")).toContain("Cihaz yanıtı bekleniyor");
    await a.tick(SAVE_WAIT_MS / 2 + SAVE_POLL_MS);
    expect(a.text("save-state")).toContain("Doğrulanamadı");
    expect(a.text("save-hint")).toContain("bilinmiyor");
    expect(a.text("save-state")).not.toContain("Uygulandı");
    expect(a.text("summary")).toContain("her 45 dakika");
    a.w.unmount();
  });

  it("does not overwrite unsaved edits when the status refreshes", async () => {
    const f = fake();
    const a = await mounted(f);
    await a.edit("weekend-limit-h", "5");
    f.state.status = status({ rules: { ...RULES, break_duration_secs: 900 } });
    await a.tick(31_000);
    expect((a.get("weekend-limit-h").element as HTMLInputElement).value).toBe("5");
    expect((a.get("break-length").element as HTMLInputElement).value).toBe("10");
    // Özet ise agent'ın güncel kurallarını gösterir.
    expect(a.text("summary")).toContain("15 dakika");
    a.w.unmount();
  });

  it("never writes policy data to the console", async () => {
    const spies = (["log", "info", "warn", "error", "debug"] as const).map((m) =>
      vi.spyOn(console, m).mockImplementation(() => undefined),
    );
    const f = fake();
    f.state.saveError = "write_failed";
    const a = await mounted(f);
    await a.edit("break-every", "30");
    await a.get("save").trigger("click");
    await flushPromises();
    f.state.loadError = "agent_unreachable";
    await a.tick(31_000);
    for (const s of spies) expect(s).not.toHaveBeenCalled();
    a.w.unmount();
  });
});

describe("demo source and app mode", () => {
  it("the demo is clearly marked, uses the example values and evaluates nothing", async () => {
    const demo = createDemoParentSource(() => T0);
    const s = await demo.load();
    expect(s.rules).toEqual(DEMO_RULES);
    expect(policySummary(s.rules)[0]).toBe("Günlük süre: hafta içi 2 saat, hafta sonu 3 saat.");
    expect(policySummary(s.rules)[1]).toBe("Mola: her 45 dakika kullanımda 10 dakika.");
    // Önizleme girdiden bağımsız, sabit ve işaretli.
    const p1 = await demo.preview(DEMO_RULES);
    const p2 = await demo.preview({ ...DEMO_RULES, daily_limit_secs: 60, weekday_limit_secs: 60 });
    expect(p1.demo).toBe(true);
    expect(p2.evaluation).toEqual(p1.evaluation);
    // Kaydetme yalnız bellekte; çakışma da benzetilir.
    await demo.save(0, { ...DEMO_RULES, break_duration_secs: 900 });
    expect((await demo.load()).base_revision).toBe(1);
    await demo.save(0, DEMO_RULES);
    const after = await demo.load();
    expect(after.base_revision).toBe(1);
    expect(after.history[0]?.outcome).toBe("REJECTED_CONFLICT");

    vi.useFakeTimers();
    const w = mount(ParentApp, { props: { source: createDemoParentSource(() => T0) } });
    await flushPromises();
    expect(w.get('[data-testid="demo-banner"]').text()).toContain("gerçek Agent verisi değildir");
    expect(w.get('[data-testid="preview-demo"]').text()).toContain("sabit bir örnektir");
    w.unmount();
  });

  it("the parent interface is never the default", async () => {
    expect(await resolveAppMode(false, "")).toBe("child");
    expect(await resolveAppMode(false, "?parent")).toBe("parent");
    expect(await resolveAppMode(false, "?mode=parent")).toBe("child");
    // Tauri içinde komut yoksa / hata verirse çocuk arayüzü.
    expect(await resolveAppMode(true, "?parent")).toBe("child");
  });

  it("the child app still has no way to change the rules", async () => {
    const f = fakeSource(
      connectedView({ screen_time: { ...screenTime(), evaluation: evaluation() } }),
    );
    const w = mount(App, { props: { source: f.source, motion: false } });
    await flushPromises();
    const home = w.get('[data-testid="home"]');
    expect(home.find('[data-testid="policy-form"]').exists()).toBe(false);
    expect(home.find('[data-testid="save"]').exists()).toBe(false);
    expect(home.findAll('input[type="number"], input[type="time"], select')).toHaveLength(0);
    expect(w.text()).not.toContain(trParent.save.button);
    w.unmount();
  });
});
