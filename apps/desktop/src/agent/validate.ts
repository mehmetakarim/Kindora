// Kaynaktan (Tauri olayı / komut yanıtı) gelen verinin çalışma zamanı
// doğrulaması (P1.E.7). TypeScript türleri derleme zamanındadır; buradaki
// denetimler bozuk bir yükün arayüzü çökertmesini veya yanlış bir durumun
// (ör. var olmayan bir "serbest") gösterilmesini önler.
//
// Kurallar:
// - Üst düzey biçim bozuksa görünüm reddedilir (`null`); çağıran veri göstermez.
// - Bağlantı yokken agent verisi, kullanım süresi ve kısıtlama asla taşınmaz.
// - Bozuk kullanım süresi gösterilmez (`null`); uydurma sayı üretilmez.
// - Bozuk kısıtlama `UNAVAILABLE` olur; "kısıtlama yok" sayılmaz.
// - Bozuk politika değerlendirmesi (P1.F) taşınmaz ve `policy_problem` olarak
//   işaretlenir; "izinli" sayılmaz, kullanım süresi gösterilmeye devam eder.

import type {
  AgentInfo,
  AgentView,
  HelperState,
  LinkState,
  PolicyEvaluation,
  RestrictionState,
  RestrictionView,
  ScreenTimeStatus,
} from "./types";

/** `ipc_protocol::MAX_RESTRICTION_REMAINING_MS` (30 dk). */
export const MAX_RESTRICTION_REMAINING_MS = 1_800_000;

const LINKS: readonly LinkState[] = ["connecting", "connected", "disconnected", "unauthorized"];
const HELPERS: readonly HelperState[] = ["starting", "running", "missing", "exited", "stopping"];
const RESTRICTIONS: readonly RestrictionState[] = [
  "DISABLED",
  "FREE",
  "RESTRICTED",
  "UNAVAILABLE",
  "UNSUPPORTED",
];
const USAGE = ["ACTIVE", "IDLE", "SESSION_LOCKED", "SUSPENDED", "UNKNOWN"];
const PHASES = ["NORMAL", "FIRST_WARNING", "FINAL_WARNING", "BREAK_DUE", "BREAK_COMPLETE"];
const NOTICES = [
  "BREAK_FIRST_WARNING",
  "BREAK_FINAL_WARNING",
  "BREAK_STARTED",
  "BREAK_COMPLETED",
  "LIMIT_REACHED",
];
const CODE = /^[a-z0-9_]{1,48}$/;
const DEGRADED_CODE = /^[A-Z_]{1,48}$/;
const VERDICTS = ["ALLOWED", "BREAK_TIME", "DAILY_LIMIT_REACHED", "OUTSIDE_ALLOWED_HOURS"];
/** `ipc_protocol` sınırları. */
export const POLICY_EVALUATION_VERSION = 1;
export const MAX_ALLOWED_WINDOWS_PER_DAY = 4;
export const MINUTES_PER_DAY = 1440;
const MAX_DEGRADED_CODES = 8;

type Rec = Record<string, unknown>;

function isRecord(v: unknown): v is Rec {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}
/** Sonlu, negatif olmayan sayı. */
function isCount(v: unknown): v is number {
  return typeof v === "number" && Number.isFinite(v) && v >= 0;
}
function isOptCount(v: unknown): boolean {
  return v === undefined || v === null || isCount(v);
}
function isOneOf<T extends string>(v: unknown, set: readonly T[]): v is T {
  return typeof v === "string" && (set as readonly string[]).includes(v);
}
function allCounts(r: Rec, keys: readonly string[]): boolean {
  return keys.every((k) => isCount(r[k]));
}

export function sanitizeRestriction(raw: unknown, now: number): RestrictionView | null {
  if (raw === null || raw === undefined) return null;
  const invalid: RestrictionView = {
    state: "UNAVAILABLE",
    detail: "invalid_view",
    computed_at_ms: now,
  };
  if (!isRecord(raw)) return invalid;
  const { state, detail, remaining_ms: remaining, computed_at_ms: at } = raw;
  if (!isOneOf(state, RESTRICTIONS) || !isCount(at)) return invalid;
  if (detail !== undefined && (typeof detail !== "string" || !CODE.test(detail))) return invalid;
  const view: RestrictionView = { state, computed_at_ms: at };
  if (detail !== undefined) view.detail = detail;
  if (state === "RESTRICTED") {
    if (
      !isCount(remaining) ||
      !Number.isInteger(remaining) ||
      remaining === 0 ||
      remaining > MAX_RESTRICTION_REMAINING_MS
    ) {
      return invalid;
    }
    view.remaining_ms = remaining;
  } else if (remaining !== undefined && remaining !== null) {
    return invalid;
  }
  return view;
}

function isInt(v: unknown, min: number, max: number): v is number {
  return typeof v === "number" && Number.isInteger(v) && v >= min && v <= max;
}

/**
 * Politika değerlendirmesini doğrular (`PolicyEvaluation::validate` ile aynı
 * kurallar). Geçerliyse yalnız bilinen alanları taşıyan bir kopya, değilse
 * hata kodu döner.
 */
export function sanitizeEvaluation(raw: unknown): PolicyEvaluation | string {
  if (!isRecord(raw)) return "evaluation_shape";
  if (raw.version !== POLICY_EVALUATION_VERSION) return "evaluation_version";
  if (!isOneOf(raw.verdict, VERDICTS as readonly PolicyEvaluation["verdict"][])) {
    return "evaluation_verdict";
  }
  if (typeof raw.usage_allowed !== "boolean" || raw.usage_allowed !== (raw.verdict === "ALLOWED")) {
    return "evaluation_allowed_mismatch";
  }
  if (raw.enforcement !== "DISPLAY_ONLY") return "evaluation_enforcement";
  if (!isInt(raw.weekday, 1, 7)) return "evaluation_weekday";
  if (
    (raw.day_kind !== "WEEKDAY" && raw.day_kind !== "WEEKEND") ||
    (raw.day_kind === "WEEKEND") !== raw.weekday >= 6
  ) {
    return "evaluation_day_kind";
  }
  if (!isInt(raw.local_minute, 0, MINUTES_PER_DAY - 1)) return "evaluation_minute";
  if (
    !isInt(raw.limit_secs, 0, 86_400) ||
    !isCount(raw.used_secs) ||
    !isCount(raw.remaining_secs) ||
    raw.remaining_secs !== Math.max(0, raw.limit_secs - raw.used_secs)
  ) {
    return "evaluation_limit";
  }
  let windows: [number, number][] | undefined;
  if (raw.allowed_windows !== undefined && raw.allowed_windows !== null) {
    const w = raw.allowed_windows;
    if (!Array.isArray(w) || w.length > MAX_ALLOWED_WINDOWS_PER_DAY) return "evaluation_windows";
    windows = [];
    let prevEnd = 0;
    for (const pair of w as unknown[]) {
      if (!Array.isArray(pair) || pair.length !== 2) return "evaluation_windows";
      const [a, b] = pair as unknown[];
      if (!isInt(a, 0, MINUTES_PER_DAY) || !isInt(b, 0, MINUTES_PER_DAY) || a >= b || a < prevEnd) {
        return "evaluation_windows";
      }
      prevEnd = b;
      windows.push([a, b]);
    }
  }
  const outside = raw.verdict === "OUTSIDE_ALLOWED_HOURS";
  const has = (v: unknown) => v !== undefined && v !== null;
  if (!isOptCount(raw.window_ends_in_secs) || !isOptCount(raw.next_window_in_secs)) {
    return "evaluation_window_fields";
  }
  if ((outside && has(raw.window_ends_in_secs)) || (!outside && has(raw.next_window_in_secs))) {
    return "evaluation_window_fields";
  }
  if (has(raw.next_window_start_min) && !isInt(raw.next_window_start_min, 0, MINUTES_PER_DAY - 1)) {
    return "evaluation_next_window";
  }
  if (raw.verdict === "DAILY_LIMIT_REACHED" && raw.remaining_secs !== 0) {
    return "evaluation_limit_verdict";
  }
  if (!isCount(raw.usable_now_secs) || raw.usage_allowed === (raw.usable_now_secs === 0)) {
    return "evaluation_usable";
  }
  let degraded: string[] | undefined;
  if (raw.degraded !== undefined && raw.degraded !== null) {
    const d = raw.degraded;
    if (
      !Array.isArray(d) ||
      d.length > MAX_DEGRADED_CODES ||
      !d.every((c) => typeof c === "string" && DEGRADED_CODE.test(c))
    ) {
      return "evaluation_degraded";
    }
    degraded = d as string[];
  }
  const out: PolicyEvaluation = {
    version: POLICY_EVALUATION_VERSION,
    verdict: raw.verdict,
    usage_allowed: raw.usage_allowed,
    enforcement: "DISPLAY_ONLY",
    day_kind: raw.day_kind,
    weekday: raw.weekday,
    local_minute: raw.local_minute,
    limit_secs: raw.limit_secs,
    used_secs: raw.used_secs,
    remaining_secs: raw.remaining_secs,
    usable_now_secs: raw.usable_now_secs,
  };
  if (windows !== undefined) out.allowed_windows = windows;
  if (has(raw.window_ends_in_secs)) out.window_ends_in_secs = raw.window_ends_in_secs as number;
  if (has(raw.next_window_in_secs)) out.next_window_in_secs = raw.next_window_in_secs as number;
  if (has(raw.next_window_start_min)) {
    out.next_window_start_min = raw.next_window_start_min;
  }
  if (degraded !== undefined && degraded.length > 0) out.degraded = degraded;
  return out;
}

/**
 * Kullanım süresi ile değerlendirmeyi birlikte doğrular. Değerlendirme bozuksa
 * ya da durumun geri kalanıyla çelişiyorsa taşınmaz; `problem` hata kodudur.
 */
export function sanitizeScreenTimeWithPolicy(raw: unknown): {
  status: ScreenTimeStatus | null;
  problem?: string;
} {
  const base = sanitizeScreenTime(raw);
  if (base === null) return { status: null };
  const { evaluation, ...rest } = base;
  const rawEval: unknown = evaluation;
  const status: ScreenTimeStatus = rest;
  if (rawEval === undefined || rawEval === null) return { status };
  const e = sanitizeEvaluation(rawEval);
  if (typeof e === "string") return { status, problem: e };
  if (
    e.limit_secs !== status.daily_limit_secs ||
    e.remaining_secs !== status.remaining_secs ||
    e.used_secs !== status.today.active_secs
  ) {
    return { status, problem: "evaluation_mismatch" };
  }
  status.evaluation = e;
  return { status };
}

export function sanitizeScreenTime(raw: unknown): ScreenTimeStatus | null {
  if (!isRecord(raw)) return null;
  const { today, policy, measurement, storage, notices } = raw;
  if (
    typeof raw.day !== "string" ||
    !isOneOf(raw.state, USAGE) ||
    !isOneOf(raw.break_phase, PHASES) ||
    !allCounts(raw, ["daily_limit_secs", "remaining_secs", "computed_at_ms"]) ||
    typeof raw.limit_reached !== "boolean" ||
    typeof raw.clock_adjusted_today !== "boolean" ||
    !isOptCount(raw.next_break_in_secs) ||
    !isOptCount(raw.break_remaining_secs)
  ) {
    return null;
  }
  if (
    !isRecord(today) ||
    !allCounts(today, ["active_secs", "idle_secs", "locked_secs", "suspended_secs", "unknown_secs"])
  ) {
    return null;
  }
  if (
    !isRecord(policy) ||
    typeof policy.source !== "string" ||
    typeof policy.status !== "string" ||
    !allCounts(policy, [
      "version",
      "daily_limit_secs",
      "break_interval_secs",
      "break_duration_secs",
      "first_warning_secs",
      "final_warning_secs",
      "idle_threshold_secs",
    ])
  ) {
    return null;
  }
  if (
    !isRecord(measurement) ||
    typeof measurement.source !== "string" ||
    !isOptCount(measurement.last_report_age_ms) ||
    !isOptCount(measurement.competing_reports) ||
    (measurement.reporter !== undefined &&
      measurement.reporter !== null &&
      (!isRecord(measurement.reporter) || !isCount(measurement.reporter.since_ms)))
  ) {
    return null;
  }
  if (
    !isRecord(storage) ||
    typeof storage.persistent !== "boolean" ||
    typeof storage.recovered !== "boolean" ||
    !isCount(storage.schema_version)
  ) {
    return null;
  }
  if (
    !Array.isArray(notices) ||
    !notices.every((n) => isRecord(n) && typeof n.id === "string" && isOneOf(n.kind, NOTICES))
  ) {
    return null;
  }
  return raw as unknown as ScreenTimeStatus;
}

function sanitizeAgent(raw: unknown): AgentInfo | null {
  if (
    !isRecord(raw) ||
    typeof raw.version !== "string" ||
    (raw.run_mode !== "SERVICE" && raw.run_mode !== "CONSOLE") ||
    !allCounts(raw, ["uptime_secs", "connected_clients", "round_trip_ms"]) ||
    typeof raw.healthy !== "boolean" ||
    !Array.isArray(raw.checks) ||
    !raw.checks.every((c) => isRecord(c) && typeof c.name === "string" && typeof c.ok === "boolean")
  ) {
    return null;
  }
  return raw as unknown as AgentInfo;
}

/**
 * Kaynaktan gelen görünümü doğrular. `null`: yük kullanılamaz (çağıran hiçbir
 * agent verisi göstermez). Hiçbir zaman istisna fırlatmaz.
 */
export function sanitizeView(raw: unknown, now: number = Date.now()): AgentView | null {
  if (!isRecord(raw)) return null;
  if (!isOneOf(raw.link, LINKS) || !isOneOf(raw.helper, HELPERS)) return null;
  if (!allCounts(raw, ["helper_restarts", "attempt", "updated_ms"])) return null;
  if (typeof raw.closing !== "boolean") return null;
  if (!isOptCount(raw.retry_in_ms) || !isOptCount(raw.last_success_ms)) return null;

  const agent = raw.link === "connected" ? sanitizeAgent(raw.agent) : null;
  // "Bağlı" ama agent bilgisi yok/bozuk: bağlantı kanıtı yoktur.
  if (raw.link === "connected" && agent === null) return null;
  const connected = raw.link === "connected";
  const screenTime = connected ? sanitizeScreenTimeWithPolicy(raw.screen_time) : { status: null };

  const view: AgentView = {
    helper: raw.helper,
    helper_restarts: raw.helper_restarts as number,
    link: raw.link,
    attempt: raw.attempt as number,
    retry_in_ms: (raw.retry_in_ms as number | null | undefined) ?? null,
    link_reason: typeof raw.link_reason === "string" ? raw.link_reason : null,
    agent,
    screen_time: screenTime.status,
    restriction: connected ? sanitizeRestriction(raw.restriction, now) : null,
    last_success_ms: (raw.last_success_ms as number | null | undefined) ?? null,
    closing: raw.closing,
    updated_ms: raw.updated_ms as number,
  };
  if (typeof raw.helper_detail === "string") view.helper_detail = raw.helper_detail;
  // Rust katmanının bildirdiği hata da, burada bulunan da aynı alana yazılır.
  const problem =
    screenTime.problem ??
    (connected && typeof raw.policy_problem === "string" && CODE.test(raw.policy_problem)
      ? raw.policy_problem
      : undefined);
  if (problem !== undefined) view.policy_problem = problem;
  return view;
}
