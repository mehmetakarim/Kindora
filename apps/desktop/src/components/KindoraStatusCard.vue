<script setup lang="ts">
import {
  PhClock,
  PhCoffee,
  PhHeart,
  PhHourglassMedium,
  PhMoonStars,
  PhPlugs,
} from "@phosphor-icons/vue";
import { computed } from "vue";
import type { KindoraStatus } from "../agent/presentation";
import { tr } from "../i18n/tr";
import KdStatusChip from "./KdStatusChip.vue";

// P1.E.7 / P1.F — tek, salt okunur durum kartı. Bugünkü kullanım, kalan hak,
// sıradaki mola, izinli saatler ve etkin mola tek yerde ve tek kaynaktan
// (agent) gösterilir. Kuralları değiştiren, kısıtlamayı başlatan, uzatan veya
// kaldıran hiçbir denetim içermez.
const props = defineProps<{ status: KindoraStatus }>();

const R = 34;
const C = 2 * Math.PI * R;
const dash = computed(() => C * (props.status.ratio ?? 0));

const icon = computed(() => {
  switch (props.status.kind) {
    case "BREAK":
      return PhCoffee;
    case "ALLOWED":
      return PhHeart;
    case "LIMIT_REACHED":
      return PhMoonStars;
    case "OUTSIDE_HOURS":
      return PhClock;
    case "UNAVAILABLE":
    case "NO_LINK":
      return PhPlugs;
    default:
      return PhHourglassMedium;
  }
});
</script>

<template>
  <section
    class="kd-card kd-status"
    :class="`kd-status--${status.kind.toLowerCase().replace('_', '-')}`"
    aria-labelledby="status-heading"
    data-testid="status-card"
    :data-kind="status.kind"
    :data-break-source="status.breakSource ?? undefined"
  >
    <header class="kd-status__head">
      <h2 id="status-heading" class="kd-status__heading">{{ tr.status.heading }}</h2>
      <KdStatusChip :tone="status.tone" :label="status.chip" data-testid="status-chip" />
    </header>

    <!-- Durum değişince ekran okuyucuya bir kez duyurulur; geri sayım duyurulmaz. -->
    <div class="kd-status__main" role="status" aria-live="polite">
      <span class="kd-status__icon" aria-hidden="true">
        <component :is="icon" :size="30" weight="duotone" />
      </span>
      <div class="kd-status__copy">
        <p class="kd-status__title" data-testid="status-title">{{ status.title }}</p>
        <p v-if="status.text" class="kd-status__text" data-testid="status-text">
          {{ status.text }}
        </p>
      </div>
    </div>

    <p
      v-if="status.countdown"
      class="kd-status__countdown"
      aria-live="off"
      data-testid="status-countdown"
    >
      {{ status.countdown }}
    </p>

    <div v-if="status.usage || status.tracking" class="kd-status__usage">
      <svg
        v-if="status.ratio !== null"
        class="kd-ring"
        viewBox="0 0 80 80"
        width="80"
        height="80"
        aria-hidden="true"
      >
        <circle cx="40" cy="40" :r="R" class="kd-ring__track" />
        <circle
          cx="40"
          cy="40"
          :r="R"
          class="kd-ring__value"
          :class="{ 'kd-ring__value--low': status.low }"
          :stroke-dasharray="`${dash} ${C}`"
          transform="rotate(-90 40 40)"
        />
      </svg>
      <div class="kd-status__usage-copy">
        <p v-if="status.usage" class="kd-status__usage-main" data-testid="status-usage">
          {{ status.usage }}
        </p>
        <p v-if="status.tracking" class="kd-status__usage-sub" data-testid="status-tracking">
          {{ status.tracking }}
        </p>
      </div>
    </div>

    <dl v-if="status.facts.length > 0" class="kd-status__facts" data-testid="status-facts">
      <div v-for="fact in status.facts" :key="fact.id" class="kd-status__fact">
        <dt>{{ fact.label }}</dt>
        <dd :data-testid="`fact-${fact.id}`">{{ fact.value }}</dd>
        <dd v-if="fact.hint" class="kd-status__fact-hint" :data-testid="`fact-${fact.id}-hint`">
          {{ fact.hint }}
        </dd>
      </div>
    </dl>

    <ul v-if="status.notes.length > 0" class="kd-status__notes" data-testid="status-notes">
      <li v-for="note in status.notes" :key="note">{{ note }}</li>
    </ul>

    <div v-if="status.meta" class="kd-status__meta">
      <p data-testid="policy">{{ tr.status.meta.policy }}: {{ status.meta.policy }}</p>
      <p data-testid="last-measured">
        {{ tr.status.meta.lastMeasured }}: {{ status.meta.lastMeasured }}
      </p>
      <p data-testid="background">{{ status.meta.background }}</p>
    </div>

    <p class="kd-status__note">{{ tr.status.readOnly }}</p>
  </section>
</template>

<style scoped>
.kd-status {
  padding: 24px;
  border-radius: 28px;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.kd-status__head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.kd-status__heading {
  font-size: 15px;
  font-weight: 600;
  color: var(--kd-ink-3);
  margin: 0;
}
.kd-status__main {
  display: flex;
  align-items: center;
  gap: 16px;
  min-width: 0;
}
.kd-status__icon {
  flex: none;
  display: grid;
  place-items: center;
  width: 56px;
  height: 56px;
  border-radius: 18px;
  background: var(--kd-neutral-tint);
  color: var(--kd-ink-2);
}
.kd-status--allowed .kd-status__icon {
  background: var(--kd-success-tint);
  color: var(--kd-success-text);
}
.kd-status--break .kd-status__icon,
.kd-status--limit-reached .kd-status__icon,
.kd-status--outside-hours .kd-status__icon {
  background: var(--kd-secondary-tint);
  color: var(--kd-secondary-text);
}
.kd-status--unavailable .kd-status__icon,
.kd-status--no-link .kd-status__icon {
  background: var(--kd-warning-tint);
  color: var(--kd-warning-text);
}
.kd-status__copy {
  min-width: 0;
}
.kd-status__title {
  margin: 0;
  font-family: "Fredoka", "Onest", system-ui, sans-serif;
  font-weight: 600;
  font-size: 24px;
  line-height: 1.2;
  overflow-wrap: anywhere;
}
.kd-status__text {
  margin: 4px 0 0;
  color: var(--kd-ink-2);
}
.kd-status__countdown {
  margin: 0;
  padding: 14px 18px;
  border-radius: 18px;
  background: var(--kd-secondary-tint);
  color: var(--kd-secondary-text);
  font-family: "Fredoka", "Onest", system-ui, sans-serif;
  font-weight: 600;
  font-size: 22px;
  font-variant-numeric: tabular-nums;
}
.kd-status__usage {
  padding-top: 16px;
  border-top: 1px solid var(--kd-line);
  display: flex;
  align-items: center;
  gap: 16px;
  min-width: 0;
}
.kd-status__usage-copy {
  min-width: 0;
}
.kd-ring {
  flex: none;
}
.kd-ring__track {
  fill: none;
  stroke: var(--kd-neutral-tint);
  stroke-width: 10;
}
.kd-ring__value {
  fill: none;
  stroke: var(--kd-primary);
  stroke-width: 10;
  stroke-linecap: round;
  transition: stroke-dasharray 400ms ease;
}
/* Az kalınca amber; çocuk tarafında danger rengi yok. */
.kd-ring__value--low {
  stroke: var(--kd-warning-text);
}
.kd-status__facts {
  margin: 0;
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
  gap: 12px;
}
.kd-status__fact {
  min-width: 0;
  padding: 12px 14px;
  border-radius: 16px;
  background: var(--kd-neutral-tint);
}
.kd-status__fact dt {
  font-size: 13px;
  font-weight: 500;
  color: var(--kd-ink-3);
}
.kd-status__fact dd {
  margin: 2px 0 0;
  font-family: "Fredoka", "Onest", system-ui, sans-serif;
  font-weight: 600;
  font-size: 18px;
  overflow-wrap: anywhere;
}
.kd-status__fact dd.kd-status__fact-hint {
  font-family: inherit;
  font-weight: 400;
  font-size: 13px;
  color: var(--kd-ink-3);
}
.kd-status__notes {
  margin: 0;
  padding: 10px 14px 10px 30px;
  border-radius: 14px;
  background: var(--kd-warning-tint);
  color: var(--kd-warning-text);
  font-size: 14px;
}
.kd-status__meta p {
  margin: 0;
  font-size: 13px;
  color: var(--kd-ink-3);
}
.kd-status__usage-main {
  margin: 0;
  font-weight: 600;
  font-size: 17px;
}
.kd-status__usage-sub {
  margin: 4px 0 0;
  color: var(--kd-ink-2);
}
.kd-status__note {
  margin: 0;
  font-size: 13px;
  color: var(--kd-ink-3);
}
@media (max-width: 560px) {
  .kd-status {
    padding: 18px;
  }
  .kd-status__title {
    font-size: 20px;
  }
}
</style>
