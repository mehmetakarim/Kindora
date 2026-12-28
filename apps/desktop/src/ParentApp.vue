<script setup lang="ts">
import {
  PhCalendarBlank,
  PhClockCountdown,
  PhCoffee,
  PhEye,
  PhHourglassMedium,
  PhInfo,
  PhListChecks,
  PhShieldCheck,
} from "@phosphor-icons/vue";
import { computed } from "vue";
import DurationInput from "./components/parent/DurationInput.vue";
import HourRangesEditor from "./components/parent/HourRangesEditor.vue";
import KdLogo from "./components/KdLogo.vue";
import KdStatusChip from "./components/KdStatusChip.vue";
import { trParent } from "./i18n/trParent";
import { DAYS, WEEKEND } from "./parent/model";
import {
  errorText,
  historyRows,
  loadErrorText,
  overviewFacts,
  policySummary,
  previewFacts,
  saveMessage,
  weekRows,
} from "./parent/present";
import { createParentSource } from "./parent/source";
import type { ParentSource } from "./parent/types";
import { useParentPolicy } from "./parent/useParentPolicy";

// P2.A — yerel ebeveyn paneli. Tek sayfa: kurallar düzenlenir, agent'ın
// önizlemesi yanında görünür, kayıt agent onaylayınca "uygulandı" olur.
// Panel politika değerlendirmez ve kısıtlama uygulamaz.
const props = withDefaults(defineProps<{ source?: ParentSource; rulesVisible?: boolean }>(), {
  source: () => createParentSource(),
  // P2.B: kabuk (ParentShell) başka sekmedeyken kurallar gizlenir, sökülmez:
  // kaydedilmemiş taslak korunur.
  rulesVisible: true,
});

const p = useParentPolicy(props.source);
const {
  status,
  loadError,
  draft,
  dirty,
  busy,
  canWrite,
  canSave,
  preview,
  previewError,
  previewing,
  current,
  saveState,
  saveCode,
} = p;

const gate = computed(() => (status.value ? trParent.gate[status.value.write_gate] : null));
const overview = computed(() => (status.value ? overviewFacts(status.value, current.value) : []));
const facts = computed(() => (preview.value ? previewFacts(preview.value) : []));
const week = computed(() => (preview.value ? weekRows(preview.value) : []));
const summary = computed(() => (status.value ? policySummary(status.value.rules) : []));
const history = computed(() => (status.value ? historyRows(status.value.history) : []));
const readOnly = computed(() => !canWrite.value || busy.value);
const saveTone = computed(() => {
  switch (saveState.value) {
    case "applied":
      return "success";
    case "failed":
    case "unverified":
      return "warning";
    case "sending":
    case "waiting":
      return "info";
    default:
      return "neutral";
  }
});
const saveHint = computed(() => {
  const msg = saveMessage(saveState.value, saveCode.value);
  if (msg !== "") return msg;
  if (!canWrite.value) return trParent.save.readOnly;
  if (!dirty.value) return trParent.save.unchanged;
  if (preview.value?.valid === false) return trParent.save.fixFirst;
  return "";
});
</script>

<template>
  <div class="kd-parent">
    <header class="kd-parent__top">
      <KdLogo :size="36" />
      <div class="kd-parent__brand">
        <h1>Kindora · {{ trParent.title }}</h1>
        <p>{{ trParent.subtitle }}</p>
      </div>
      <slot name="nav" />
    </header>

    <main v-show="rulesVisible" class="kd-parent__main">
      <div
        v-if="p.kind === 'demo'"
        class="kd-note kd-note--demo"
        role="note"
        data-testid="demo-banner"
      >
        {{ trParent.demo }}
      </div>

      <div v-if="loadError" class="kd-note kd-note--warn" role="alert" data-testid="load-error">
        <span>{{ loadErrorText(loadError) }}</span>
        <button
          type="button"
          class="btn btn-sm btn-outline-secondary"
          data-testid="reload"
          @click="p.load"
        >
          {{ trParent.retry }}
        </button>
      </div>

      <p v-if="!status && !loadError" class="kd-parent__loading">{{ trParent.loading }}</p>

      <template v-if="status && draft">
        <div
          v-if="gate"
          class="kd-note"
          :class="status.write_gate === 'DEV_ADMIN_FILE' ? 'kd-note--info' : 'kd-note--warn'"
          role="note"
          data-testid="gate-banner"
          :data-gate="status.write_gate"
        >
          <PhShieldCheck :size="20" weight="bold" aria-hidden="true" />
          <span>
            <strong>{{ gate.title }}</strong> {{ gate.text }}
            <span v-if="status.gate_detail && status.write_gate === 'UNAVAILABLE'">
              ({{ status.gate_detail }})
            </span>
          </span>
        </div>

        <!-- Genel bakış -->
        <section class="kd-card kd-sec" aria-labelledby="sec-overview" data-testid="overview">
          <h2 id="sec-overview" class="kd-sec__title">
            <PhEye :size="20" weight="bold" aria-hidden="true" />{{ trParent.overview.heading }}
          </h2>
          <dl class="kd-facts">
            <div v-for="f in overview" :key="f.id" class="kd-fact">
              <dt>{{ f.label }}</dt>
              <dd :data-testid="`overview-${f.id}`">{{ f.value }}</dd>
              <dd v-if="f.hint" class="kd-fact__hint">{{ f.hint }}</dd>
            </div>
          </dl>
          <p v-if="!current?.valid" class="kd-sec__muted" data-testid="overview-unavailable">
            {{ trParent.overview.unavailable }}
          </p>
          <p class="kd-sec__muted">
            <PhInfo :size="16" weight="bold" aria-hidden="true" />
            {{ trParent.overview.notEnforced }}
          </p>
        </section>

        <div class="kd-parent__grid">
          <form
            class="kd-parent__col"
            novalidate
            data-testid="policy-form"
            @submit.prevent="p.save"
          >
            <!-- Günlük kullanım: hafta içi / hafta sonu -->
            <section class="kd-card kd-sec" aria-labelledby="sec-limits">
              <h2 id="sec-limits" class="kd-sec__title">
                <PhHourglassMedium :size="20" weight="bold" aria-hidden="true" />
                {{ trParent.limits.heading }}
              </h2>
              <div class="kd-sec__row">
                <DurationInput
                  id="weekday-limit"
                  v-model="draft.weekdayLimitMin"
                  :label="trParent.limits.weekday"
                  :disabled="readOnly"
                />
                <DurationInput
                  id="weekend-limit"
                  v-model="draft.weekendLimitMin"
                  :label="trParent.limits.weekend"
                  :disabled="readOnly"
                />
              </div>
            </section>

            <!-- İzin verilen saatler -->
            <section class="kd-card kd-sec" aria-labelledby="sec-hours">
              <h2 id="sec-hours" class="kd-sec__title">
                <PhClockCountdown :size="20" weight="bold" aria-hidden="true" />
                {{ trParent.hours.heading }}
              </h2>
              <div class="kd-sec__row kd-sec__row--top">
                <div class="kd-sec__block">
                  <label class="form-check kd-check">
                    <input
                      v-model="draft.weekdayHoursOn"
                      class="form-check-input"
                      type="checkbox"
                      :disabled="readOnly"
                      data-testid="weekday-hours-on"
                    />
                    <span class="form-check-label">{{ trParent.hours.weekdayToggle }}</span>
                  </label>
                  <HourRangesEditor
                    v-if="draft.weekdayHoursOn"
                    id="weekday-hours"
                    v-model="draft.weekdayHours"
                    :disabled="readOnly"
                  />
                  <p v-else class="kd-sec__muted">{{ trParent.hours.anyTime }}</p>
                </div>
                <div class="kd-sec__block">
                  <label class="form-check kd-check">
                    <input
                      v-model="draft.weekendHoursOn"
                      class="form-check-input"
                      type="checkbox"
                      :disabled="readOnly"
                      data-testid="weekend-hours-on"
                    />
                    <span class="form-check-label">{{ trParent.hours.weekendToggle }}</span>
                  </label>
                  <HourRangesEditor
                    v-if="draft.weekendHoursOn"
                    id="weekend-hours"
                    v-model="draft.weekendHours"
                    :disabled="readOnly"
                  />
                  <p v-else class="kd-sec__muted">{{ trParent.hours.anyTime }}</p>
                </div>
              </div>
            </section>

            <!-- Mola düzeni -->
            <section class="kd-card kd-sec" aria-labelledby="sec-breaks">
              <h2 id="sec-breaks" class="kd-sec__title">
                <PhCoffee :size="20" weight="bold" aria-hidden="true" />{{
                  trParent.breaks.heading
                }}
              </h2>
              <div class="kd-sec__row">
                <label class="kd-inline">
                  <span>{{ trParent.breaks.every }}</span>
                  <input
                    v-model.number="draft.breakEveryMin"
                    class="form-control kd-inline__num"
                    type="number"
                    min="1"
                    max="240"
                    step="5"
                    :disabled="readOnly"
                    data-testid="break-every"
                  />
                  <span>{{ trParent.breaks.everySuffix }}</span>
                </label>
                <label class="kd-inline">
                  <span>{{ trParent.breaks.length }}</span>
                  <input
                    v-model.number="draft.breakLengthMin"
                    class="form-control kd-inline__num"
                    type="number"
                    min="1"
                    max="60"
                    step="1"
                    :disabled="readOnly"
                    data-testid="break-length"
                  />
                  <span>{{ trParent.breaks.lengthSuffix }}</span>
                </label>
              </div>
            </section>

            <!-- Haftalık çizelge -->
            <section class="kd-card kd-sec" aria-labelledby="sec-schedule">
              <h2 id="sec-schedule" class="kd-sec__title">
                <PhCalendarBlank :size="20" weight="bold" aria-hidden="true" />
                {{ trParent.schedule.heading }}
              </h2>
              <p class="kd-sec__muted">{{ trParent.schedule.intro }}</p>
              <div
                v-for="d in DAYS"
                :key="d"
                class="kd-day"
                :class="{ 'kd-day--weekend': WEEKEND.includes(d) }"
                :data-testid="`day-${d}`"
              >
                <h3 class="kd-day__name">{{ trParent.days[d] }}</h3>
                <div class="kd-day__rules">
                  <label class="form-check kd-check">
                    <input
                      v-model="draft.days[d].customLimit"
                      class="form-check-input"
                      type="checkbox"
                      :disabled="readOnly"
                      :data-testid="`day-${d}-custom-limit`"
                    />
                    <span class="form-check-label">{{ trParent.schedule.customLimit }}</span>
                  </label>
                  <DurationInput
                    v-if="draft.days[d].customLimit"
                    :id="`day-${d}-limit`"
                    v-model="draft.days[d].limitMin"
                    :label="trParent.schedule.customLimit"
                    :disabled="readOnly"
                  />
                  <label class="kd-inline">
                    <span>{{ trParent.schedule.hoursMode }}</span>
                    <select
                      v-model="draft.days[d].hoursMode"
                      class="form-select kd-inline__select"
                      :disabled="readOnly"
                      :data-testid="`day-${d}-hours-mode`"
                    >
                      <option value="inherit">{{ trParent.schedule.mode.inherit }}</option>
                      <option value="custom">{{ trParent.schedule.mode.custom }}</option>
                      <option value="none">{{ trParent.schedule.mode.none }}</option>
                    </select>
                  </label>
                  <HourRangesEditor
                    v-if="draft.days[d].hoursMode === 'custom'"
                    :id="`day-${d}-hours`"
                    v-model="draft.days[d].hours"
                    :disabled="readOnly"
                  />
                </div>
              </div>
            </section>
          </form>

          <div class="kd-parent__col kd-parent__col--side">
            <!-- Önizleme: agent'ın değerlendirmesi -->
            <section
              class="kd-card kd-sec kd-sec--preview"
              aria-labelledby="sec-preview"
              aria-live="polite"
              data-testid="preview"
              :data-valid="preview ? String(preview.valid) : 'unknown'"
            >
              <h2 id="sec-preview" class="kd-sec__title">
                <PhListChecks :size="20" weight="bold" aria-hidden="true" />
                {{ trParent.preview.heading }}
              </h2>
              <p class="kd-sec__muted">{{ trParent.preview.intro }}</p>
              <p v-if="previewing" class="kd-sec__muted" data-testid="preview-working">
                {{ trParent.preview.working }}
              </p>
              <p v-else-if="previewError" class="kd-note kd-note--warn" data-testid="preview-error">
                {{ trParent.preview.unavailable }} {{ loadErrorText(previewError) }}
              </p>
              <template v-else-if="preview">
                <p v-if="preview.demo" class="kd-note kd-note--demo" data-testid="preview-demo">
                  {{ trParent.preview.demo }}
                </p>
                <div
                  v-if="!preview.valid"
                  class="kd-note kd-note--warn"
                  role="alert"
                  data-testid="preview-invalid"
                >
                  <strong>{{ trParent.preview.invalid }}.</strong>
                  {{ errorText(preview.error ?? "") }}
                </div>
                <template v-else>
                  <dl class="kd-facts kd-facts--stack">
                    <div v-for="f in facts" :key="f.id" class="kd-fact">
                      <dt>{{ f.label }}</dt>
                      <dd :data-testid="`preview-${f.id}`">{{ f.value }}</dd>
                      <dd v-if="f.hint" class="kd-fact__hint" :data-testid="`preview-${f.id}-hint`">
                        {{ f.hint }}
                      </dd>
                    </div>
                  </dl>
                  <p
                    v-if="preview.evaluation?.degraded?.length"
                    class="kd-sec__muted"
                    data-testid="preview-degraded"
                  >
                    {{ trParent.preview.degraded }}: {{ preview.evaluation.degraded.join(", ") }}
                  </p>
                  <table v-if="week.length" class="kd-week" data-testid="preview-week">
                    <caption>
                      {{
                        trParent.preview.week
                      }}
                    </caption>
                    <tbody>
                      <tr v-for="row in week" :key="row.day">
                        <th scope="row">{{ row.day }}</th>
                        <td>{{ row.limit }}</td>
                        <td>{{ row.hours }}</td>
                      </tr>
                    </tbody>
                  </table>
                </template>
              </template>
            </section>

            <!-- Kaydet -->
            <section class="kd-card kd-sec kd-save" aria-label="Kaydet" data-testid="save-bar">
              <div class="kd-save__row">
                <KdStatusChip
                  :tone="saveTone"
                  :label="trParent.save.state[saveState]"
                  data-testid="save-state"
                />
                <div class="kd-save__buttons">
                  <button
                    type="button"
                    class="btn btn-outline-secondary"
                    :disabled="!dirty || busy"
                    data-testid="reset"
                    @click="p.reset"
                  >
                    {{ trParent.save.reset }}
                  </button>
                  <button
                    type="button"
                    class="btn btn-primary"
                    :disabled="!canSave"
                    data-testid="save"
                    @click="p.save"
                  >
                    {{ trParent.save.button }}
                  </button>
                </div>
              </div>
              <p v-if="saveHint" class="kd-save__hint" role="status" data-testid="save-hint">
                {{ saveHint }}
              </p>
            </section>

            <!-- Özet ve geçmiş -->
            <section class="kd-card kd-sec" aria-labelledby="sec-history" data-testid="history">
              <h2 id="sec-history" class="kd-sec__title">{{ trParent.history.heading }}</h2>
              <ul class="kd-summary" data-testid="summary">
                <li v-for="line in summary" :key="line">{{ line }}</li>
              </ul>
              <p v-if="history.length === 0" class="kd-sec__muted" data-testid="history-empty">
                {{ trParent.history.empty }}
              </p>
              <ol v-else class="kd-history">
                <li v-for="row in history" :key="row.key" data-testid="history-row">
                  <span class="kd-history__when">{{ row.when }}</span>
                  <strong :class="row.ok ? 'kd-history__ok' : 'kd-history__no'">{{
                    row.outcome
                  }}</strong>
                  <span class="kd-history__detail">{{ row.detail }}</span>
                </li>
              </ol>
              <p v-if="history.length > 0" class="kd-sec__muted">{{ trParent.history.limited }}</p>
            </section>
          </div>
        </div>
      </template>
    </main>
    <slot />
  </div>
</template>

<style scoped>
.kd-parent {
  min-height: 100vh;
  display: flex;
  flex-direction: column;
}
.kd-parent__top {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 12px;
  min-height: 72px;
  padding: 12px 28px;
  background: var(--kd-surface);
  border-bottom: 1px solid var(--kd-line);
}
.kd-parent__brand h1 {
  font-size: 20px;
  font-weight: 700;
  margin: 0;
  line-height: 1.15;
}
.kd-parent__brand p {
  margin: 0;
  font-size: 13px;
  color: var(--kd-ink-3);
}
.kd-parent__main {
  width: 100%;
  max-width: 1320px;
  margin: 0 auto;
  padding: 24px 28px 48px;
  display: flex;
  flex-direction: column;
  gap: 18px;
}
.kd-parent__loading {
  color: var(--kd-ink-2);
}
.kd-parent__grid {
  display: grid;
  grid-template-columns: minmax(0, 3fr) minmax(300px, 2fr);
  gap: 18px;
  align-items: start;
}
.kd-parent__col {
  display: flex;
  flex-direction: column;
  gap: 18px;
  min-width: 0;
}
.kd-parent__col--side {
  position: sticky;
  top: 18px;
}
.kd-note {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  margin: 0;
  padding: 12px 16px;
  border-radius: 16px;
  font-size: 14px;
  background: var(--kd-neutral-tint);
  color: var(--kd-ink);
}
.kd-note > svg {
  flex: none;
  margin-top: 1px;
}
.kd-note--warn {
  background: var(--kd-warning-tint);
  color: var(--kd-warning-text);
  justify-content: space-between;
}
.kd-note--info {
  background: var(--kd-secondary-tint);
  color: var(--kd-secondary-text);
}
.kd-note--demo {
  background: var(--kd-secondary-tint);
  color: var(--kd-secondary-text);
  border: 1px dashed currentColor;
}
.kd-sec {
  padding: 22px 24px;
  border-radius: 24px;
  display: flex;
  flex-direction: column;
  gap: 14px;
  min-width: 0;
}
.kd-sec__title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  font-size: 17px;
  font-weight: 700;
}
.kd-sec__muted {
  margin: 0;
  font-size: 14px;
  color: var(--kd-ink-2);
}
.kd-sec__muted > svg {
  vertical-align: -3px;
}
.kd-sec__row {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
  gap: 18px;
}
.kd-sec__row--top {
  align-items: start;
}
.kd-sec__block {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}
.kd-check {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  font-weight: 600;
  font-size: 14px;
}
.kd-check .form-check-input {
  margin: 0;
  float: none;
}
.kd-inline {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  font-size: 14px;
}
.kd-inline__num {
  width: 92px;
}
.kd-inline__select {
  width: auto;
  min-width: 190px;
}
.kd-day {
  display: grid;
  grid-template-columns: 110px minmax(0, 1fr);
  gap: 12px;
  padding-top: 14px;
  border-top: 1px solid var(--kd-line);
}
.kd-day__name {
  margin: 0;
  font-size: 15px;
  font-weight: 700;
}
.kd-day--weekend .kd-day__name {
  color: var(--kd-secondary-text);
}
.kd-day__rules {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}
.kd-facts {
  margin: 0;
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
  gap: 12px;
}
.kd-facts--stack {
  grid-template-columns: 1fr;
}
.kd-fact {
  min-width: 0;
  padding: 12px 14px;
  border-radius: 16px;
  background: var(--kd-neutral-tint);
}
.kd-fact dt {
  font-size: 13px;
  font-weight: 500;
  color: var(--kd-ink-3);
}
.kd-fact dd {
  margin: 2px 0 0;
  font-weight: 700;
  font-size: 16px;
  overflow-wrap: anywhere;
}
.kd-fact dd.kd-fact__hint {
  font-weight: 400;
  font-size: 13px;
  color: var(--kd-ink-3);
}
.kd-week {
  width: 100%;
  font-size: 14px;
  border-collapse: collapse;
}
.kd-week caption {
  caption-side: top;
  text-align: left;
  font-weight: 600;
  color: var(--kd-ink-2);
  padding: 0 0 6px;
}
.kd-week th,
.kd-week td {
  padding: 6px 8px 6px 0;
  border-top: 1px solid var(--kd-line);
  text-align: left;
  vertical-align: top;
  font-weight: 400;
}
.kd-week th {
  font-weight: 600;
  white-space: nowrap;
}
.kd-save__row {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.kd-save__buttons {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}
.kd-save__hint {
  margin: 0;
  font-size: 14px;
  color: var(--kd-ink-2);
}
.kd-summary {
  margin: 0;
  padding-left: 18px;
  font-size: 14px;
}
.kd-history {
  margin: 0;
  padding: 0;
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 10px;
  font-size: 14px;
}
.kd-history li {
  display: grid;
  gap: 2px;
  padding-top: 10px;
  border-top: 1px solid var(--kd-line);
}
.kd-history__when {
  color: var(--kd-ink-3);
  font-size: 13px;
}
.kd-history__ok {
  color: var(--kd-success-text);
}
.kd-history__no {
  color: var(--kd-warning-text);
}
.kd-history__detail {
  color: var(--kd-ink-2);
  overflow-wrap: anywhere;
}
@media (max-width: 960px) {
  .kd-parent__grid {
    grid-template-columns: minmax(0, 1fr);
  }
  .kd-parent__col--side {
    position: static;
  }
}
@media (max-width: 560px) {
  .kd-parent__main,
  .kd-parent__top {
    padding-left: 16px;
    padding-right: 16px;
  }
  .kd-sec {
    padding: 18px;
  }
  .kd-day {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
