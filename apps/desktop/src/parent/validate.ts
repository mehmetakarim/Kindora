// Kaynaktan gelen politika yönetimi verisinin çalışma zamanı doğrulaması.
// Bozuk yanıt gösterilmez: çağıran "doğrulanamadı" durumuna geçer.

import { sanitizeEvaluation } from "../agent/validate";
import type {
  ChangeOutcome,
  DayPreview,
  DayRules,
  HourRange,
  PolicyAdminStatus,
  PolicyChange,
  PolicyPreview,
  PolicyRules,
  WriteGate,
} from "./types";

type Rec = Record<string, unknown>;
const isRec = (v: unknown): v is Rec => typeof v === "object" && v !== null && !Array.isArray(v);
const isCount = (v: unknown): v is number =>
  typeof v === "number" && Number.isFinite(v) && Number.isInteger(v) && v >= 0;
const opt = <T>(v: unknown, ok: (x: unknown) => x is T): v is T | undefined =>
  v === undefined || v === null || ok(v);
const isStr = (v: unknown): v is string => typeof v === "string";
const CODE = /^[A-Za-z0-9_]{1,64}$/;
const TIME = /^([01]\d|2[0-4]):[0-5]\d$/;
const GATES: readonly WriteGate[] = ["DISABLED", "DEV_ADMIN_FILE", "UNAVAILABLE"];
const OUTCOMES: readonly ChangeOutcome[] = [
  "APPLIED",
  "REJECTED_INVALID",
  "REJECTED_CONFLICT",
  "REJECTED_UNTRUSTED",
  "FAILED_STORE",
];
const SOURCES = ["BUILTIN_DEFAULT", "DEV_FILE", "PARENT_LOCAL"];
const DAY_NAMES = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

function ranges(v: unknown): HourRange[] | null {
  if (!Array.isArray(v) || v.length > 4) return null;
  const out: HourRange[] = [];
  for (const p of v as unknown[]) {
    if (!Array.isArray(p) || p.length !== 2) return null;
    const [a, b] = p as unknown[];
    if (!isStr(a) || !isStr(b) || !TIME.test(a) || !TIME.test(b)) return null;
    out.push([a, b]);
  }
  return out;
}

/** Biçim denetimi (değer sınırları değil: onlar agent'ın işidir). */
export function sanitizeRules(raw: unknown): PolicyRules | null {
  if (!isRec(raw)) return null;
  const nums = [
    "daily_limit_secs",
    "break_interval_secs",
    "break_duration_secs",
    "first_warning_secs",
    "final_warning_secs",
    "idle_threshold_secs",
  ] as const;
  if (!nums.every((k) => isCount(raw[k]))) return null;
  if (!opt(raw.weekday_limit_secs, isCount) || !opt(raw.weekend_limit_secs, isCount)) return null;
  const rules: PolicyRules = {
    daily_limit_secs: raw.daily_limit_secs as number,
    break_interval_secs: raw.break_interval_secs as number,
    break_duration_secs: raw.break_duration_secs as number,
    first_warning_secs: raw.first_warning_secs as number,
    final_warning_secs: raw.final_warning_secs as number,
    idle_threshold_secs: raw.idle_threshold_secs as number,
  };
  if (isCount(raw.weekday_limit_secs)) rules.weekday_limit_secs = raw.weekday_limit_secs;
  if (isCount(raw.weekend_limit_secs)) rules.weekend_limit_secs = raw.weekend_limit_secs;
  if (raw.allowed_hours !== undefined && raw.allowed_hours !== null) {
    if (!isRec(raw.allowed_hours)) return null;
    rules.allowed_hours = {};
    for (const g of ["weekday", "weekend"] as const) {
      const v = raw.allowed_hours[g];
      if (v === undefined || v === null) continue;
      const r = ranges(v);
      if (r === null) return null;
      rules.allowed_hours[g] = r;
    }
  }
  if (raw.schedule !== undefined && raw.schedule !== null) {
    if (!isRec(raw.schedule)) return null;
    const schedule: Record<string, DayRules> = {};
    for (const [day, v] of Object.entries(raw.schedule)) {
      if (!DAY_NAMES.includes(day) || !isRec(v) || !opt(v.limit_secs, isCount)) return null;
      const d: DayRules = {};
      if (isCount(v.limit_secs)) d.limit_secs = v.limit_secs;
      if (v.allowed_hours !== undefined && v.allowed_hours !== null) {
        const r = ranges(v.allowed_hours);
        if (r === null) return null;
        d.allowed_hours = r;
      }
      schedule[day] = d;
    }
    rules.schedule = schedule;
  }
  return rules;
}

function sanitizeChange(raw: unknown): PolicyChange | null {
  if (!isRec(raw)) return null;
  if (
    !isCount(raw.at_ms) ||
    !isCount(raw.request_id) ||
    !isCount(raw.from_revision) ||
    !isCount(raw.to_revision) ||
    !isStr(raw.outcome) ||
    !(OUTCOMES as readonly string[]).includes(raw.outcome) ||
    !isStr(raw.authority) ||
    !CODE.test(raw.authority)
  ) {
    return null;
  }
  const c: PolicyChange = {
    at_ms: raw.at_ms,
    request_id: raw.request_id,
    outcome: raw.outcome as ChangeOutcome,
    from_revision: raw.from_revision,
    to_revision: raw.to_revision,
    authority: raw.authority,
  };
  if (raw.code !== undefined && raw.code !== null) {
    if (!isStr(raw.code) || !CODE.test(raw.code)) return null;
    c.code = raw.code;
  }
  return c;
}

/** `null`: yanıt kullanılamaz. */
export function sanitizeStatus(raw: unknown): PolicyAdminStatus | null {
  if (!isRec(raw)) return null;
  const rules = sanitizeRules(raw.rules);
  if (
    rules === null ||
    raw.snapshot_version !== 1 ||
    !isStr(raw.write_gate) ||
    !(GATES as readonly string[]).includes(raw.write_gate) ||
    !isStr(raw.source) ||
    !SOURCES.includes(raw.source) ||
    !isStr(raw.policy_status) ||
    !isCount(raw.base_revision) ||
    !isCount(raw.computed_at_ms) ||
    !Array.isArray(raw.history) ||
    raw.history.length > 5
  ) {
    return null;
  }
  const history: PolicyChange[] = [];
  for (const h of raw.history as unknown[]) {
    const c = sanitizeChange(h);
    if (c === null) return null;
    history.push(c);
  }
  const status: PolicyAdminStatus = {
    snapshot_version: 1,
    write_gate: raw.write_gate as WriteGate,
    source: raw.source as PolicyAdminStatus["source"],
    policy_status: raw.policy_status as PolicyAdminStatus["policy_status"],
    base_revision: raw.base_revision,
    rules,
    history,
    computed_at_ms: raw.computed_at_ms,
  };
  if (isStr(raw.gate_detail) && CODE.test(raw.gate_detail)) status.gate_detail = raw.gate_detail;
  if (raw.last_request !== undefined && raw.last_request !== null) {
    const c = sanitizeChange(raw.last_request);
    if (c === null) return null;
    status.last_request = c;
  }
  if (raw.managed !== undefined && raw.managed !== null) {
    const m = raw.managed;
    if (
      !isRec(m) ||
      !isStr(m.policy_id) ||
      !CODE.test(m.policy_id) ||
      !isCount(m.revision) ||
      !isCount(m.updated_at_ms) ||
      !isStr(m.updated_by) ||
      !CODE.test(m.updated_by) ||
      m.revision !== raw.base_revision
    ) {
      return null;
    }
    status.managed = {
      schema_version: isCount(m.schema_version) ? m.schema_version : 1,
      policy_id: m.policy_id,
      revision: m.revision,
      updated_at_ms: m.updated_at_ms,
      updated_by: m.updated_by,
    };
    if (isStr(m.device_id)) status.managed.device_id = m.device_id;
    if (isStr(m.child_id)) status.managed.child_id = m.child_id;
  }
  return status;
}

/** `null`: yanıt kullanılamaz. Geçerli ama tutarsız değerlendirme de reddedilir. */
export function sanitizePreview(raw: unknown): PolicyPreview | null {
  if (!isRec(raw) || typeof raw.valid !== "boolean" || !isCount(raw.computed_at_ms)) return null;
  const p: PolicyPreview = { valid: raw.valid, computed_at_ms: raw.computed_at_ms };
  if (raw.demo === true) p.demo = true;
  if (!raw.valid) {
    if (!isStr(raw.error) || !CODE.test(raw.error)) return null;
    p.error = raw.error;
    if (isStr(raw.error_detail)) p.error_detail = raw.error_detail.slice(0, 160);
    return p;
  }
  const e = sanitizeEvaluation(raw.evaluation);
  if (typeof e === "string") return null;
  p.evaluation = e;
  if (raw.week !== undefined && raw.week !== null) {
    if (!Array.isArray(raw.week) || raw.week.length !== 7) return null;
    const week: DayPreview[] = [];
    for (const d of raw.week as unknown[]) {
      if (!isRec(d) || !isCount(d.limit_secs)) return null;
      const day: DayPreview = { limit_secs: d.limit_secs };
      if (d.windows !== undefined && d.windows !== null) {
        if (!Array.isArray(d.windows) || d.windows.length > 4) return null;
        const w: [number, number][] = [];
        for (const pair of d.windows as unknown[]) {
          if (!Array.isArray(pair) || pair.length !== 2) return null;
          const [a, b] = pair as unknown[];
          if (!isCount(a) || !isCount(b) || a >= b || b > 1440) return null;
          w.push([a, b]);
        }
        day.windows = w;
      }
      week.push(day);
    }
    p.week = week;
  }
  if (isCount(raw.next_break_in_secs)) p.next_break_in_secs = raw.next_break_in_secs;
  return p;
}
