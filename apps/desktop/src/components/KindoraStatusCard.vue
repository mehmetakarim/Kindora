<script setup lang="ts">
import { PhCoffee, PhHeart, PhHourglassMedium, PhPlugs } from "@phosphor-icons/vue";
import { computed } from "vue";
import type { KindoraStatus } from "../agent/presentation";
import { tr } from "../i18n/tr";
import KdStatusChip from "./KdStatusChip.vue";

// P1.E.7 — salt okunur durum kartı. Agent'ın bildirdiği durumu gösterir;
// kısıtlamayı başlatan, uzatan veya kaldıran hiçbir denetim içermez.
const props = defineProps<{ status: KindoraStatus }>();

const icon = computed(() => {
  switch (props.status.kind) {
    case "RESTRICTED":
      return PhCoffee;
    case "FREE":
      return PhHeart;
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
      <p v-if="status.usage" class="kd-status__usage-main" data-testid="status-usage">
        {{ status.usage }}
      </p>
      <p v-if="status.tracking" class="kd-status__usage-sub" data-testid="status-tracking">
        {{ status.tracking }}
      </p>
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
.kd-status--free .kd-status__icon {
  background: var(--kd-success-tint);
  color: var(--kd-success-text);
}
.kd-status--restricted .kd-status__icon {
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
