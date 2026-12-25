// Panel formunun taslak modeli ve kural belgesiyle iki yönlü dönüşümü.
// Burada politika DEĞERLENDİRİLMEZ: limitin dolup dolmadığı, saatin izinli
// olup olmadığı gibi kararlar yalnız agent'ın önizlemesinden okunur.

import type { DayRules, HourRange, PolicyRules } from "./types";

export const DAYS = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] as const;
export type Day = (typeof DAYS)[number];
export const WEEKEND: readonly Day[] = ["sat", "sun"];
export const MAX_RANGES_PER_DAY = 4;

export interface RangeDraft {
  start: string;
  end: string;
}

/** `inherit`: genel kural · `custom`: bu güne özel saatler · `none`: bu gün izin yok. */
export type HoursMode = "inherit" | "custom" | "none";

export interface DayDraft {
  customLimit: boolean;
  limitMin: number;
  hoursMode: HoursMode;
  hours: RangeDraft[];
}

export interface PolicyDraft {
  weekdayLimitMin: number;
  weekendLimitMin: number;
  weekdayHoursOn: boolean;
  weekdayHours: RangeDraft[];
  weekendHoursOn: boolean;
  weekendHours: RangeDraft[];
  breakEveryMin: number;
  breakLengthMin: number;
  days: Record<Day, DayDraft>;
  /** Panelde düzenlenmez; mevcut değerler korunur. */
  firstWarningSecs: number;
  finalWarningSecs: number;
  idleThresholdSecs: number;
}

const toMin = (secs: number) => Math.max(1, Math.round(secs / 60));
const toRanges = (r: HourRange[] | undefined): RangeDraft[] =>
  (r ?? []).map(([start, end]) => ({ start, end }));
const fromRanges = (r: RangeDraft[]): HourRange[] => r.map((x) => [x.start, x.end]);

export function rulesToDraft(rules: PolicyRules): PolicyDraft {
  const weekdayLimitMin = toMin(rules.weekday_limit_secs ?? rules.daily_limit_secs);
  const weekendLimitMin = toMin(rules.weekend_limit_secs ?? rules.daily_limit_secs);
  const days = {} as Record<Day, DayDraft>;
  for (const d of DAYS) {
    const r: DayRules | undefined = rules.schedule?.[d];
    const group = WEEKEND.includes(d) ? weekendLimitMin : weekdayLimitMin;
    days[d] = {
      customLimit: r?.limit_secs !== undefined,
      limitMin: r?.limit_secs !== undefined ? toMin(r.limit_secs) : group,
      hoursMode:
        r?.allowed_hours === undefined
          ? "inherit"
          : r.allowed_hours.length === 0
            ? "none"
            : "custom",
      hours: toRanges(r?.allowed_hours),
    };
  }
  return {
    weekdayLimitMin,
    weekendLimitMin,
    weekdayHoursOn: rules.allowed_hours?.weekday !== undefined,
    weekdayHours: toRanges(rules.allowed_hours?.weekday),
    weekendHoursOn: rules.allowed_hours?.weekend !== undefined,
    weekendHours: toRanges(rules.allowed_hours?.weekend),
    breakEveryMin: toMin(rules.break_interval_secs),
    breakLengthMin: toMin(rules.break_duration_secs),
    days,
    firstWarningSecs: rules.first_warning_secs,
    finalWarningSecs: rules.final_warning_secs,
    idleThresholdSecs: rules.idle_threshold_secs,
  };
}

const int = (v: number) => (Number.isFinite(v) ? Math.round(v) : 0);

/**
 * Taslaktan kural belgesi. Uyarı süreleri mola aralığına sığacak biçimde
 * kısaltılır (son uyarı < ilk uyarı < mola aralığı); başka hiçbir değer
 * "düzeltilmez" — geçersiz girdi olduğu gibi agent'a gider ve orada reddedilir.
 */
export function draftToRules(d: PolicyDraft): PolicyRules {
  const interval = int(d.breakEveryMin) * 60;
  const first = Math.max(20, Math.min(d.firstWarningSecs, Math.floor(interval / 2)));
  const final = Math.max(10, Math.min(d.finalWarningSecs, Math.floor(first / 2)));
  const rules: PolicyRules = {
    daily_limit_secs: int(d.weekdayLimitMin) * 60,
    weekday_limit_secs: int(d.weekdayLimitMin) * 60,
    weekend_limit_secs: int(d.weekendLimitMin) * 60,
    break_interval_secs: interval,
    break_duration_secs: int(d.breakLengthMin) * 60,
    first_warning_secs: first,
    final_warning_secs: final,
    idle_threshold_secs: d.idleThresholdSecs,
  };
  if (d.weekdayHoursOn || d.weekendHoursOn) {
    rules.allowed_hours = {};
    if (d.weekdayHoursOn) rules.allowed_hours.weekday = fromRanges(d.weekdayHours);
    if (d.weekendHoursOn) rules.allowed_hours.weekend = fromRanges(d.weekendHours);
  }
  const schedule: Record<string, DayRules> = {};
  for (const day of DAYS) {
    const x = d.days[day];
    const r: DayRules = {};
    if (x.customLimit) r.limit_secs = int(x.limitMin) * 60;
    if (x.hoursMode === "none") r.allowed_hours = [];
    if (x.hoursMode === "custom") r.allowed_hours = fromRanges(x.hours);
    if (r.limit_secs !== undefined || r.allowed_hours !== undefined) schedule[day] = r;
  }
  if (Object.keys(schedule).length > 0) rules.schedule = schedule;
  return rules;
}

/** Karşılaştırma için kararlı metin (anahtar sırası sabit). */
export function rulesKey(rules: PolicyRules): string {
  const sort = (v: unknown): unknown => {
    if (Array.isArray(v)) return v.map(sort);
    if (v !== null && typeof v === "object") {
      return Object.fromEntries(
        Object.entries(v as Record<string, unknown>)
          .filter(([, x]) => x !== undefined)
          .sort(([a], [b]) => a.localeCompare(b))
          .map(([k, x]) => [k, sort(x)]),
      );
    }
    return v;
  };
  return JSON.stringify(sort(rules));
}

/** "2 saat", "45 dakika", "1 saat 30 dakika". */
export function formatMinutesLong(totalMin: number): string {
  const m = Math.max(0, Math.round(totalMin));
  const h = Math.floor(m / 60);
  const rest = m % 60;
  if (h > 0 && rest > 0) return `${String(h)} saat ${String(rest)} dakika`;
  if (h > 0) return `${String(h)} saat`;
  return `${String(rest)} dakika`;
}

/** Dakika → "16:00"; 1440 → "24:00". */
export function minuteLabel(minute: number): string {
  const m = Math.max(0, Math.min(1440, Math.floor(minute)));
  return `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
}

/** Kaydetme durumları (AGENTS.md §5.5 komut durumları). */
export type SaveState = "ready" | "sending" | "waiting" | "applied" | "failed" | "unverified";
