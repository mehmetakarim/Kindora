// Saf sunum mantığı: AgentView → ekrandaki metin, ton ve maskot anı.
// Bileşenlerden bağımsız test edilir (src/__tests__/presentation.spec.ts).

import { tr } from "../i18n/tr";
import type {
  AgentView,
  HelperState,
  LinkState,
  Notice,
  NoticeKind,
  PolicyEvaluation,
  PolicyVerdict,
  RestrictionView,
  RunMode,
  ScreenTimeStatus,
  UsageState,
} from "./types";

/** Durum çipinin tonu. Çocuk arayüzünde danger (mercan) kullanılmaz. */
export type Tone = "success" | "warning" | "info" | "neutral";

export interface ConnectionStatus {
  tone: Tone;
  label: string;
  /** Erişilebilir açıklama (renge ek olarak kelime + ikon). */
  detail: string;
}

export function connectionStatus(view: AgentView): ConnectionStatus {
  if (view.closing) {
    return { tone: "neutral", label: "Kapanıyor", detail: "Kindora güvenli şekilde kapanıyor." };
  }
  if (view.helper === "missing") {
    return {
      tone: "warning",
      label: "Bağlantı yok",
      detail: "kindora-helper.exe, Kindora ile aynı klasörde bulunamadı.",
    };
  }
  switch (view.link) {
    case "connected":
      return { tone: "success", label: "Bağlı", detail: "Kindora Agent yanıt veriyor." };
    case "unauthorized":
      return {
        tone: "warning",
        label: "Yetkilendirilmedi",
        detail: "Agent bu bağlantıyı tanımadı. Üç Kindora dosyası aynı klasörde olmalı.",
      };
    case "connecting":
      return view.last_success_ms === null && view.attempt === 0
        ? { tone: "info", label: "Bağlanıyor", detail: "Kindora Agent aranıyor." }
        : {
            tone: "info",
            label: "Yeniden bağlanıyor",
            detail: "Kindora Agent'a yeniden bağlanılıyor.",
          };
    case "disconnected":
      return { tone: "warning", label: "Bağlantı yok", detail: "Kindora Agent'a ulaşılamıyor." };
  }
}

export function runModeLabel(mode: RunMode): string {
  return mode === "SERVICE" ? "Windows servisi" : "Konsol (geliştirme)";
}

export function helperLabel(state: HelperState): string {
  const labels: Record<HelperState, string> = {
    starting: "Başlatılıyor",
    running: "Çalışıyor",
    missing: "Bulunamadı",
    exited: "Kapandı — yeniden başlatılacak",
    stopping: "Kapatılıyor",
  };
  return labels[state];
}

export function formatDuration(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = s % 60;
  if (h > 0) return `${String(h)} sa ${String(m)} dk`;
  if (m > 0) return `${String(m)} dk ${String(sec)} sn`;
  return `${String(sec)} sn`;
}

export function formatClock(ms: number): string {
  return new Date(ms).toLocaleTimeString("tr-TR", {
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
}

/** "10:42:05 · 3 sn önce" */
export function formatLastSuccess(ms: number | null, now: number): string {
  if (ms === null) return "Henüz yok";
  const ago = Math.max(0, Math.round((now - ms) / 1000));
  const rel = ago < 2 ? "az önce" : `${formatDuration(ago)} önce`;
  return `${formatClock(ms)} · ${rel}`;
}

export function reconnectText(view: AgentView): string {
  if (view.link === "connected") return "Gerekmiyor";
  if (view.helper === "missing") return "Helper bulunamadı; 10 sn'de bir yeniden aranıyor";
  if (view.helper === "exited") {
    return `Helper yeniden başlatılıyor (${String(view.helper_restarts)}. kez)`;
  }
  if (view.retry_in_ms !== null && view.attempt > 0) {
    const secs = Math.max(1, Math.round(view.retry_in_ms / 1000));
    return `${String(view.attempt)}. deneme başarısız · ${String(secs)} sn içinde tekrar`;
  }
  return view.link === "connecting" ? "Bağlanılıyor…" : "Bekleniyor";
}

/** Konsept maskot çizimindeki durum adları (design Phase 1 `mascot()`). */
export type MascotPose =
  | "greeting"
  | "happy"
  | "idle"
  | "thinking"
  | "sleeping"
  | "permission"
  | "reminder"
  | "break"
  | "encourage";

export type MascotMoment =
  "welcome" | "connected" | "disconnected" | "reconnecting" | "unauthorized" | "closing";

export interface MascotLine {
  moment:
    MascotMoment | NoticeKind | "normal" | "quiet" | "unmeasured" | "restricted" | "outsideHours";
  pose: MascotPose;
  text: string;
}

const LINES: Record<MascotMoment, Omit<MascotLine, "moment">> = {
  welcome: { pose: "greeting", text: "Merhaba! Ben Filiz. Kindora'yı hazırlıyorum." },
  connected: { pose: "happy", text: "Kindora Agent'a bağlandım. Her şey yolunda." },
  disconnected: {
    pose: "idle",
    text: "Kindora Agent'a şu an ulaşamıyorum. Merak etme, kendiliğinden tekrar deneyeceğim.",
  },
  reconnecting: { pose: "thinking", text: "Yeniden bağlanmaya çalışıyorum…" },
  unauthorized: {
    pose: "permission",
    text: "Agent bu bağlantıyı tanımadı. Kindora dosyalarının aynı klasörde olması gerekiyor.",
  },
  closing: { pose: "sleeping", text: "Kindora güvenli şekilde kapanıyor. Görüşmek üzere!" },
};

export function mascotMoment(view: AgentView): MascotMoment {
  if (view.closing) return "closing";
  if (view.link === "connected") return "connected";
  if (view.link === "unauthorized") return "unauthorized";
  if (view.last_success_ms === null && view.attempt === 0 && view.helper !== "missing") {
    return "welcome";
  }
  // İlk kopuşta "bağlantı kesildi", süren denemelerde "yeniden bağlanılıyor".
  return view.link === "connecting" || view.attempt >= 2 ? "reconnecting" : "disconnected";
}

export function mascotLine(view: AgentView): MascotLine {
  const moment = mascotMoment(view);
  return { moment, ...LINES[moment] };
}

export function isLinkState(value: string): value is LinkState {
  return ["connecting", "connected", "disconnected", "unauthorized"].includes(value);
}

// ---------------------------------------------------------------------------
// P1.C — kullanım süresi ve mola sunumu. Değerler agent'tan gelir; burada
// yalnız biçimlendirilir. Mola geri sayımı iki ölçüm arasında yerel saatle
// yumuşatılır ama agent'ın verdiği değerin dışına çıkamaz.

/** "1 sa 25 dk", "12 dk", "1 dk'dan az". */
export function formatMinutes(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  if (s < 60) return "1 dk'dan az";
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (h > 0) return m > 0 ? `${String(h)} sa ${String(m)} dk` : `${String(h)} sa`;
  return `${String(m)} dk`;
}

/** "04:07" */
export function formatCountdown(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  return `${String(Math.floor(s / 60)).padStart(2, "0")}:${String(s % 60).padStart(2, "0")}`;
}

export function breakCountdown(st: ScreenTimeStatus, now: number): number | null {
  if (st.break_phase !== "BREAK_DUE" || st.break_remaining_secs === undefined) return null;
  const elapsed = Math.max(0, Math.floor((now - st.computed_at_ms) / 1000));
  return Math.max(0, Math.min(st.break_remaining_secs, st.break_remaining_secs - elapsed));
}

export function usageStateLabel(state: UsageState): string {
  return tr.usage[state];
}

export function usageTone(state: UsageState): Tone {
  if (state === "ACTIVE") return "success";
  if (state === "UNKNOWN") return "warning";
  return "neutral";
}

/** Arka plan ölçümünün durumu (P1.D): pencere kapalıyken ölçüm sürer mi. */
export type BackgroundMeasurement = "on" | "windowOnly" | "none";

export function backgroundMeasurement(st: ScreenTimeStatus): BackgroundMeasurement {
  const kind = st.measurement.reporter?.kind;
  if (kind === "BACKGROUND_LOGON_TASK" || kind === "BACKGROUND_MANUAL") return "on";
  if (st.measurement.reporter) return "windowOnly";
  return "none";
}

export function backgroundText(st: ScreenTimeStatus): string {
  return tr.background[backgroundMeasurement(st)];
}

export function reporterText(st: ScreenTimeStatus): string {
  const r = st.measurement.reporter;
  if (!r) return "Yok";
  const parts: string[] = [r.kind ? tr.reporterKind[r.kind] : tr.reporterKind.unspecified];
  if (r.pid !== undefined) parts.push(`PID ${String(r.pid)}`);
  if (r.session_id !== undefined) parts.push(`oturum ${String(r.session_id)}`);
  return parts.join(" · ");
}

export function unknownReasonText(reason: string | undefined): string {
  if (reason === undefined) return "—";
  return tr.unknownReason[reason] ?? reason;
}

/** Halka için kullanılan oran (0–1). */
export function usedRatio(st: ScreenTimeStatus): number {
  if (st.daily_limit_secs <= 0) return 0;
  return Math.min(1, st.today.active_secs / st.daily_limit_secs);
}

export function nextBreakText(st: ScreenTimeStatus, now: number): string {
  switch (st.break_phase) {
    case "BREAK_DUE": {
      const left = breakCountdown(st, now) ?? 0;
      return `Mola zamanı · ${formatCountdown(left)} kaldı`;
    }
    case "BREAK_COMPLETE":
      return "Mola tamamlandı";
    default:
      return st.next_break_in_secs === undefined
        ? "—"
        : `${formatMinutes(st.next_break_in_secs)} kullanım sonra`;
  }
}

export function policyText(st: ScreenTimeStatus): string {
  const p = st.policy;
  const source =
    p.source === "DEV_FILE"
      ? `${tr.policySource.DEV_FILE} v${String(p.version)}`
      : tr.policySource.BUILTIN_DEFAULT;
  return p.status === "OK" ? source : `${source} · ${tr.policyStatus[p.status]}`;
}

/** Kapatılmamış ilk bildirim; aynı anda yalnız biri gösterilir. */
export function visibleNotice(
  st: ScreenTimeStatus | null,
  dismissed: ReadonlySet<string>,
): Notice | null {
  return st?.notices.find((n) => !dismissed.has(n.id)) ?? null;
}

const NOTICE_LINES: Record<Notice["kind"], { pose: MascotPose; text: string }> = {
  BREAK_FIRST_WARNING: { pose: "reminder", text: tr.filiz.breakSoon },
  BREAK_FINAL_WARNING: { pose: "reminder", text: tr.filiz.breakFinal },
  BREAK_STARTED: { pose: "break", text: tr.filiz.breakNow },
  BREAK_COMPLETED: { pose: "happy", text: tr.filiz.breakDone },
  LIMIT_REACHED: { pose: "encourage", text: tr.filiz.limitReached },
};

/**
 * Filiz'in sözü. Bağlantı/kapanış anları önceliklidir (P1.B); bağlıyken
 * kullanım süresi anları gelir. Sessiz modda yalnız mola ve süre uyarıları
 * konuşulur (normal iltifat yok → metin boş).
 */
export function filizLine(
  view: AgentView,
  dismissed: ReadonlySet<string>,
  quiet: boolean,
): MascotLine {
  const base = mascotLine(view);
  const st = view.screen_time;
  if (base.moment !== "connected" || st === null) return base;
  // Mola (agent'ın bildirdiği kısıtlama) diğer sözlerden önce gelir; sessiz
  // modda da söylenir.
  if (view.restriction?.state === "RESTRICTED") {
    return { moment: "restricted", pose: "break", text: tr.status.title.BREAK };
  }
  // İzinli saat dışı: sessiz modda da söylenir (bilgilendirme, iltifat değil).
  if (policyVerdict(view) === "OUTSIDE_ALLOWED_HOURS") {
    return { moment: "outsideHours", pose: "idle", text: tr.filiz.outsideHours };
  }
  const notice = visibleNotice(st, dismissed);
  if (notice !== null) return { moment: notice.kind, ...NOTICE_LINES[notice.kind] };
  if (st.state === "UNKNOWN")
    return { moment: "unmeasured", pose: "thinking", text: tr.filiz.unmeasured };
  if (quiet) return { moment: "quiet", pose: "idle", text: "" };
  return {
    moment: "normal",
    pose: st.state === "ACTIVE" ? "happy" : "idle",
    text: tr.filiz.normal,
  };
}

/** Uyarı süresi agent'ın uyguladığı politikadan alınır (ör. DEV hızlı testte 1 dk). */
export function noticeText(n: Notice, st: ScreenTimeStatus): string {
  switch (n.kind) {
    case "BREAK_FIRST_WARNING":
      return tr.notice.BREAK_FIRST_WARNING(formatMinutes(st.policy.first_warning_secs));
    case "BREAK_FINAL_WARNING":
      return tr.notice.BREAK_FINAL_WARNING(formatMinutes(st.policy.final_warning_secs));
    default:
      return tr.notice[n.kind];
  }
}

// ---------------------------------------------------------------------------
// P1.E.7 / P1.F — tek durum kartı: bağlantı, bugünkü kullanım, kalan hak,
// sıradaki mola, izinli saatler ve etkin mola (kısıtlama veya politika).
// Bütün değerler agent'ın son geçerli anlık görüntüsünden gelir. Masaüstü
// kısıtlamanın bittiğine kendi saatiyle karar vermez: durum yalnız agent'ın
// yeni anlık görüntüsüyle değişir.

/** "1 saat 24 dakika", "24 dakika", "2 saat", "1 dakikadan az". */
export function formatLongDuration(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  if (s < 60) return "1 dakikadan az";
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (h > 0) return m > 0 ? `${String(h)} saat ${String(m)} dakika` : `${String(h)} saat`;
  return `${String(m)} dakika`;
}

/**
 * Anlık görüntü bundan eskiyse geri sayım ilerletilmez. Köprü 2 sn'de bir
 * yoklar; birkaç yoklama kaçtıysa yerel saatle tahmin sürdürülmez.
 */
export const RESTRICTION_STALE_MS = 10_000;

export interface RestrictionCountdown {
  /** Gösterilecek kalan saniye. Agent'ın bildirdiği değeri asla aşmaz. */
  secs: number;
  /** Anlık görüntü eski (veya saat geri gitmiş): değer dondurulmuştur. */
  stale: boolean;
}

/**
 * Yalnız `RESTRICTED` için. İki anlık görüntü arasında gösterim yerel saatle
 * yumuşatılır; bu yalnız görseldir. En çok [`RESTRICTION_STALE_MS`] kadar
 * ilerler, agent'ın değerinin üstüne çıkmaz ve durumu değiştirmez.
 */
export function restrictionCountdown(
  r: RestrictionView | null,
  now: number,
): RestrictionCountdown | null {
  if (r?.state !== "RESTRICTED" || r.remaining_ms === undefined) return null;
  const age = now - r.computed_at_ms;
  const stale = age > RESTRICTION_STALE_MS || age < -RESTRICTION_STALE_MS;
  const elapsed = Math.min(Math.max(0, age), RESTRICTION_STALE_MS);
  return { secs: Math.max(0, Math.ceil((r.remaining_ms - elapsed) / 1000)), stale };
}

/** Kartın ana durumu. Tek bir öncelik sırasıyla seçilir (ADR-0017 §7). */
export type StatusKind =
  | "ALLOWED"
  | "BREAK"
  | "LIMIT_REACHED"
  | "OUTSIDE_HOURS"
  | "UNAVAILABLE"
  | "NO_LINK"
  | "STARTING"
  | "CLOSING";

/** Molanın kaynağı: agent'ın uyguladığı kısıtlama veya politika hatırlatması. */
export type BreakSource = "restriction" | "policy";

export interface StatusFact {
  id: "remaining" | "next-break" | "hours";
  label: string;
  value: string;
  hint?: string;
}

export interface KindoraStatus {
  kind: StatusKind;
  tone: Tone;
  chip: string;
  title: string;
  text: string;
  /** Yalnız `BREAK`. */
  countdown: string | null;
  breakSource: BreakSource | null;
  /** Bugünkü kullanım cümlesi; agent verisi yoksa `null` (uydurma sayı yok). */
  usage: string | null;
  /** Etkin/boşta cümlesi; agent verisi yoksa `null`. */
  tracking: string | null;
  /** Kalan hak, sıradaki mola, izinli saatler. Agent verisi yoksa boş. */
  facts: StatusFact[];
  /** Günlük hakkın kullanılan oranı (0–1); agent verisi yoksa `null`. */
  ratio: number | null;
  /** Günlük hakkın %15'i veya azı kaldı. */
  low: boolean;
  /** Çocuğa dönük kısa açıklamalar (ör. bilgiler kesin olmayabilir). */
  notes: string[];
  /** Küçük yazılı teknik satırlar; agent verisi yoksa `null`. */
  meta: { policy: string; lastMeasured: string; background: string } | null;
}

/** Dakika → "16:00"; 1440 → "24:00". */
export function formatMinuteOfDay(minute: number): string {
  const m = Math.max(0, Math.min(1440, Math.floor(minute)));
  return `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
}

/**
 * Agent'ın politika sonucu. Değerlendirme göndermeyen eski agent için aynı
 * yanıtın üst düzey alanlarından (agent verisi) türetilir; arayüz kendi
 * hesabını yapmaz. Doğrulanamayan değerlendirme `null` döner.
 */
export function policyVerdict(view: AgentView): PolicyVerdict | null {
  const st = view.screen_time;
  if (st === null || view.policy_problem !== undefined) return null;
  if (st.evaluation) return st.evaluation.verdict;
  if (st.limit_reached) return "DAILY_LIMIT_REACHED";
  return st.break_phase === "BREAK_DUE" ? "BREAK_TIME" : "ALLOWED";
}

const VERDICT_KIND: Record<PolicyVerdict, StatusKind> = {
  ALLOWED: "ALLOWED",
  BREAK_TIME: "BREAK",
  DAILY_LIMIT_REACHED: "LIMIT_REACHED",
  OUTSIDE_ALLOWED_HOURS: "OUTSIDE_HOURS",
};

function statusKind(view: AgentView): StatusKind {
  if (view.closing) return "CLOSING";
  if (view.link !== "connected") {
    const first =
      view.link === "connecting" &&
      view.last_success_ms === null &&
      view.attempt === 0 &&
      view.helper !== "missing";
    return first ? "STARTING" : "NO_LINK";
  }
  // Agent'ın uyguladığı mola ekrandadır: her şeyden önce gelir.
  if (view.restriction?.state === "RESTRICTED") return "BREAK";
  const verdict = policyVerdict(view);
  // Bağlı ama sonuç yok ya da doğrulanamadı: "izinli" değil, "bilinmiyor".
  return verdict === null ? "UNAVAILABLE" : VERDICT_KIND[verdict];
}

const STATUS_TONE: Record<StatusKind, Tone> = {
  ALLOWED: "success",
  // Mola, dolan süre ve saat dışı birer uyarı değildir: çocuk tarafında sakin ton.
  BREAK: "neutral",
  LIMIT_REACHED: "neutral",
  OUTSIDE_HOURS: "neutral",
  UNAVAILABLE: "warning",
  NO_LINK: "warning",
  STARTING: "info",
  CLOSING: "neutral",
};

/** Politika molasının geri sayımı; kısıtlama geri sayımıyla aynı kurallar. */
export function policyBreakCountdown(
  st: ScreenTimeStatus | null,
  now: number,
): RestrictionCountdown | null {
  if (st === null || st.break_phase !== "BREAK_DUE" || st.break_remaining_secs === undefined) {
    return null;
  }
  const age = now - st.computed_at_ms;
  const stale = age > RESTRICTION_STALE_MS || age < -RESTRICTION_STALE_MS;
  const elapsed = Math.min(Math.max(0, age), RESTRICTION_STALE_MS);
  const secs = Math.max(0, Math.ceil((st.break_remaining_secs * 1000 - elapsed) / 1000));
  return { secs, stale };
}

function outsideHoursText(e: PolicyEvaluation | undefined): string {
  if (e?.next_window_in_secs === undefined || e.next_window_start_min === undefined) {
    return tr.status.outside.none;
  }
  const clock = formatMinuteOfDay(e.next_window_start_min);
  const toMidnight = (1440 - e.local_minute) * 60;
  if (e.next_window_start_min > e.local_minute && e.next_window_in_secs <= toMidnight) {
    return tr.status.outside.today(clock);
  }
  return e.next_window_in_secs <= toMidnight + 86_400
    ? tr.status.outside.tomorrow(clock)
    : tr.status.outside.later;
}

function statusFacts(st: ScreenTimeStatus): StatusFact[] {
  const e = st.evaluation;
  const dayKind = e ? ` (${tr.status.dayKind[e.day_kind]})` : "";
  const facts: StatusFact[] = [
    {
      id: "remaining",
      label: tr.status.facts.remaining,
      value: st.limit_reached
        ? tr.status.facts.remainingNone
        : formatLongDuration(st.remaining_secs),
      hint: tr.status.facts.limit(formatLongDuration(st.daily_limit_secs)) + dayKind,
    },
    {
      id: "next-break",
      label: tr.status.facts.nextBreak,
      value:
        st.break_phase === "BREAK_DUE" || st.next_break_in_secs === undefined
          ? tr.status.facts.nextBreakNow
          : tr.status.facts.nextBreakIn(formatLongDuration(st.next_break_in_secs)),
      hint: tr.status.facts.breakRule(
        formatLongDuration(st.policy.break_interval_secs),
        formatLongDuration(st.policy.break_duration_secs),
      ),
    },
  ];
  if (e) {
    const w = e.allowed_windows;
    facts.push({
      id: "hours",
      label: tr.status.facts.hours,
      value:
        w === undefined
          ? tr.status.facts.hoursAny
          : w.length === 0
            ? tr.status.facts.hoursNone
            : w.map(([a, b]) => `${formatMinuteOfDay(a)}–${formatMinuteOfDay(b)}`).join(", "),
    });
  }
  return facts;
}

export function kindoraStatus(view: AgentView, now: number): KindoraStatus {
  const kind = statusKind(view);
  const st = view.link === "connected" && !view.closing ? view.screen_time : null;
  const restricted = kind === "BREAK" && view.restriction?.state === "RESTRICTED";
  const breakSource: BreakSource | null =
    kind === "BREAK" ? (restricted ? "restriction" : "policy") : null;
  let countdown: string | null = null;
  if (kind === "BREAK") {
    const c = restricted
      ? restrictionCountdown(view.restriction, now)
      : policyBreakCountdown(st, now);
    if (c === null || c.stale) countdown = tr.status.countdownStale;
    else if (c.secs === 0) countdown = tr.status.countdownEnding;
    else countdown = tr.status.countdown(formatCountdown(c.secs));
  }
  let text: string = tr.status.text[kind];
  if (kind === "BREAK" && !restricted) text = tr.status.breakReminder;
  if (kind === "OUTSIDE_HOURS") text = outsideHoursText(st?.evaluation);

  const connected = kind !== "NO_LINK" && kind !== "STARTING" && kind !== "CLOSING";
  const notes: string[] = [];
  if (connected && st !== null) {
    if (view.policy_problem !== undefined) notes.push(tr.status.notes.policyProblem);
    else if ((st.evaluation?.degraded?.length ?? 0) > 0) notes.push(tr.status.notes.degraded);
    const r = view.restriction;
    if (r === null || r.state === "UNAVAILABLE") notes.push(tr.status.notes.restrictionUnknown);
  }
  return {
    kind,
    tone: STATUS_TONE[kind],
    chip: tr.status.chip[kind],
    title: tr.status.title[kind],
    text,
    countdown,
    breakSource,
    usage: st ? tr.status.usageToday(formatLongDuration(st.today.active_secs)) : null,
    tracking: st ? tr.status.tracking[st.state] : connected ? tr.status.usageUnavailable : null,
    facts: st ? statusFacts(st) : [],
    ratio: st ? usedRatio(st) : null,
    low: st !== null && st.remaining_secs <= st.daily_limit_secs * 0.15,
    notes,
    meta: st
      ? {
          policy: policyText(st),
          lastMeasured: formatLastSuccess(st.computed_at_ms, now),
          background: backgroundText(st),
        }
      : null,
  };
}

/** Tanılama satırı: "RESTRICTED", "DISABLED · not_enabled". */
export function restrictionDiagText(r: RestrictionView | null): string {
  if (r === null) return "Bilgi yok";
  return r.detail === undefined ? r.state : `${r.state} · ${r.detail}`;
}

/**
 * Tanılama satırı: "ALLOWED · yalnız gösterim", "DAILY_LIMIT_REACHED · yalnız
 * gösterim · CLOCK_ADJUSTED", "Doğrulanamadı · evaluation_mismatch".
 */
export function policyDiagText(st: ScreenTimeStatus | null, problem: string | undefined): string {
  if (problem !== undefined) return `${tr.diag.policyInvalid} · ${problem}`;
  const e = st?.evaluation;
  if (!e) return tr.diag.policyMissing;
  return [e.verdict, tr.diag.displayOnly, ...(e.degraded ?? [])].join(" · ");
}
