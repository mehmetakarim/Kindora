// Ebeveyn panelinin saf sunum mantığı: agent'ın yanıtı → ekrandaki metinler.
// Politika burada DEĞERLENDİRİLMEZ; sonuçlar agent'ın önizlemesinden okunur.

import { formatClock, formatLongDuration } from "../agent/presentation";
import { trParent } from "../i18n/trParent";
import { DAYS, formatMinutesLong, minuteLabel, type SaveState } from "./model";
import type {
  HourRange,
  PolicyAdminStatus,
  PolicyChange,
  PolicyPreview,
  PolicyRules,
} from "./types";

export interface Fact {
  id: string;
  label: string;
  value: string;
  hint?: string;
}

export function loadErrorText(code: string): string {
  return trParent.loadError[code] ?? trParent.loadErrorFallback;
}

/** Agent'ın ret / hata kodunun ebeveyne dönük açıklaması. */
export function errorText(code: string): string {
  return trParent.errors[code] ?? trParent.errorFallback(code);
}

function dateTime(ms: number): string {
  const d = new Date(ms);
  const date = d.toLocaleDateString("tr-TR", { day: "2-digit", month: "2-digit", year: "numeric" });
  return `${date} ${formatClock(ms)}`;
}

/** Genel bakış: bugünkü kullanım ve yürürlükteki politika. */
export function overviewFacts(status: PolicyAdminStatus, current: PolicyPreview | null): Fact[] {
  const e = current?.valid ? current.evaluation : undefined;
  const facts: Fact[] = [];
  if (e) {
    facts.push(
      { id: "used", label: trParent.overview.usedToday, value: formatLongDuration(e.used_secs) },
      {
        id: "remaining",
        label: trParent.overview.remaining,
        value:
          e.remaining_secs === 0
            ? trParent.preview.limitReached
            : formatLongDuration(e.remaining_secs),
        hint: trParent.preview.limit(formatLongDuration(e.limit_secs)),
      },
      {
        id: "now",
        label: trParent.overview.now,
        value: trParent.overview.verdict[e.verdict] ?? e.verdict,
      },
    );
  }
  const source = trParent.overview.source[status.source] ?? status.source;
  const parts = [source];
  if (status.managed) {
    parts.push(trParent.overview.revision(status.managed.revision));
    parts.push(trParent.overview.updated(dateTime(status.managed.updated_at_ms)));
  }
  facts.push({ id: "policy", label: trParent.overview.policy, value: parts.join(" · ") });
  return facts;
}

/** Önizleme: taslak kuralların bugünkü etkisi (agent'ın hesabı). */
export function previewFacts(p: PolicyPreview): Fact[] {
  const e = p.evaluation;
  if (!p.valid || !e) return [];
  const reached = e.remaining_secs === 0;
  const facts: Fact[] = [
    {
      id: "remaining",
      label: trParent.preview.remaining,
      value: reached ? trParent.preview.limitReached : formatLongDuration(e.remaining_secs),
      hint: trParent.preview.limit(formatLongDuration(e.limit_secs)),
    },
    {
      id: "limit-ends",
      label: trParent.preview.limitEnds,
      value: reached
        ? trParent.preview.limitReached
        : trParent.preview.limitEndsValue(formatLongDuration(e.remaining_secs)),
    },
    {
      id: "next-break",
      label: trParent.preview.nextBreak,
      value:
        p.next_break_in_secs === undefined
          ? trParent.preview.breakNow
          : trParent.preview.nextBreakValue(formatLongDuration(p.next_break_in_secs)),
    },
  ];
  let hours: Fact;
  if (e.verdict === "OUTSIDE_ALLOWED_HOURS") {
    hours = {
      id: "hours",
      label: trParent.preview.hoursNow,
      value: trParent.preview.outside,
      hint:
        e.next_window_start_min === undefined
          ? trParent.preview.outsideEffect
          : `${trParent.preview.outsideNext(minuteLabel(e.next_window_start_min))}. ${trParent.preview.outsideEffect}`,
    };
  } else if (e.window_ends_in_secs !== undefined) {
    hours = {
      id: "hours",
      label: trParent.preview.hoursNow,
      value: trParent.preview.inside(formatLongDuration(e.window_ends_in_secs)),
      hint: trParent.preview.outsideEffect,
    };
  } else {
    hours = { id: "hours", label: trParent.preview.hoursNow, value: trParent.preview.insideAny };
  }
  facts.push(hours);
  return facts;
}

/** Haftalık görünüm satırları (agent'ın döndürdüğü yürürlükteki kurallar). */
export function weekRows(p: PolicyPreview): { day: string; limit: string; hours: string }[] {
  return (p.week ?? []).map((d, i) => ({
    day: trParent.days[DAYS[i] ?? "mon"],
    limit: formatLongDuration(d.limit_secs),
    hours:
      d.windows === undefined
        ? trParent.preview.weekAny
        : d.windows.length === 0
          ? trParent.preview.weekNone
          : d.windows.map(([a, b]) => `${minuteLabel(a)}–${minuteLabel(b)}`).join(", "),
  }));
}

const rangeText = (r: HourRange[] | undefined) =>
  r === undefined
    ? trParent.history.anyTime
    : r.length === 0
      ? trParent.history.noTime
      : r.map(([a, b]) => `${a}–${b}`).join(", ");

/** Yürürlükteki kuralların düz yazı özeti. */
export function policySummary(rules: PolicyRules): string[] {
  const min = (secs: number) => formatMinutesLong(Math.round(secs / 60));
  const lines = [
    trParent.history.summaryLimits(
      min(rules.weekday_limit_secs ?? rules.daily_limit_secs),
      min(rules.weekend_limit_secs ?? rules.daily_limit_secs),
    ),
    trParent.history.summaryBreak(min(rules.break_interval_secs), min(rules.break_duration_secs)),
    rules.allowed_hours
      ? trParent.history.summaryHours(
          rangeText(rules.allowed_hours.weekday),
          rangeText(rules.allowed_hours.weekend),
        )
      : trParent.history.summaryHoursNone,
  ];
  const custom = DAYS.filter((d) => rules.schedule?.[d] !== undefined).map((d) => trParent.days[d]);
  if (custom.length > 0) lines.push(trParent.history.summaryCustomDays(custom.join(", ")));
  return lines;
}

export interface HistoryRow {
  key: string;
  when: string;
  outcome: string;
  ok: boolean;
  detail: string;
}

export function historyRows(history: PolicyChange[]): HistoryRow[] {
  return history.map((c, i) => {
    const parts = [trParent.history.revision(c.from_revision, c.to_revision)];
    if (c.code !== undefined) parts.push(errorText(c.code));
    parts.push(trParent.history.authority[c.authority] ?? c.authority);
    return {
      key: `${String(c.at_ms)}-${String(c.request_id)}-${String(i)}`,
      when: dateTime(c.at_ms),
      outcome: trParent.history.outcome[c.outcome],
      ok: c.outcome === "APPLIED",
      detail: parts.join(" · "),
    };
  });
}

/** Kaydet çubuğundaki açıklama. */
export function saveMessage(state: SaveState, code: string | null): string {
  switch (state) {
    case "applied":
      return trParent.save.applied;
    case "failed":
      return code === null
        ? trParent.save.failedKeep
        : code === "base_revision_mismatch"
          ? errorText(code)
          : `${errorText(code)} ${trParent.save.failedKeep}`;
    case "unverified":
      return trParent.save.unverified;
    default:
      return "";
  }
}
