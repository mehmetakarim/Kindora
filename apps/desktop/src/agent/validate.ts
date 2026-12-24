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

import type {
  AgentInfo,
  AgentView,
  HelperState,
  LinkState,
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

  const view: AgentView = {
    helper: raw.helper,
    helper_restarts: raw.helper_restarts as number,
    link: raw.link,
    attempt: raw.attempt as number,
    retry_in_ms: (raw.retry_in_ms as number | null | undefined) ?? null,
    link_reason: typeof raw.link_reason === "string" ? raw.link_reason : null,
    agent,
    screen_time: connected ? sanitizeScreenTime(raw.screen_time) : null,
    restriction: connected ? sanitizeRestriction(raw.restriction, now) : null,
    last_success_ms: (raw.last_success_ms as number | null | undefined) ?? null,
    closing: raw.closing,
    updated_ms: raw.updated_ms as number,
  };
  if (typeof raw.helper_detail === "string") view.helper_detail = raw.helper_detail;
  return view;
}
