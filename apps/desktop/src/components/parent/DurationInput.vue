<script setup lang="ts">
import { computed } from "vue";
import { trParent } from "../../i18n/trParent";

// Süre girişi: saat + dakika. Değer dakikadır. Sınırlar burada zorlanmaz;
// geçersiz değer agent'ın önizlemesinde hata olarak görünür.
const props = defineProps<{ modelValue: number; id: string; label: string; disabled?: boolean }>();
const emit = defineEmits<{ "update:modelValue": [value: number] }>();

const hours = computed(() => Math.floor(Math.max(0, props.modelValue) / 60));
const minutes = computed(() => Math.max(0, props.modelValue) % 60);
const num = (e: Event) => {
  const v = Number((e.target as HTMLInputElement).value);
  return Number.isFinite(v) && v >= 0 ? Math.floor(v) : 0;
};
function setHours(e: Event) {
  emit("update:modelValue", num(e) * 60 + minutes.value);
}
function setMinutes(e: Event) {
  emit("update:modelValue", hours.value * 60 + num(e));
}
</script>

<template>
  <fieldset class="kd-duration" :disabled="disabled">
    <legend class="kd-duration__label">{{ label }}</legend>
    <div class="kd-duration__inputs">
      <input
        :id="`${id}-h`"
        class="form-control kd-duration__num"
        type="number"
        min="0"
        max="24"
        step="1"
        inputmode="numeric"
        :value="hours"
        :disabled="disabled"
        :aria-label="`${label} — ${trParent.limits.hours}`"
        :data-testid="`${id}-h`"
        @change="setHours"
      />
      <span class="kd-duration__unit">{{ trParent.limits.hours }}</span>
      <input
        :id="`${id}-m`"
        class="form-control kd-duration__num"
        type="number"
        min="0"
        max="59"
        step="5"
        inputmode="numeric"
        :value="minutes"
        :disabled="disabled"
        :aria-label="`${label} — ${trParent.limits.minutes}`"
        :data-testid="`${id}-m`"
        @change="setMinutes"
      />
      <span class="kd-duration__unit">{{ trParent.limits.minutes }}</span>
    </div>
  </fieldset>
</template>

<style scoped>
.kd-duration {
  border: 0;
  padding: 0;
  margin: 0;
  min-width: 0;
}
.kd-duration__label {
  float: none;
  font-size: 14px;
  font-weight: 600;
  margin: 0 0 6px;
  padding: 0;
}
.kd-duration__inputs {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.kd-duration__num {
  width: 68px;
}
.kd-duration__unit {
  color: var(--kd-ink-2);
  font-size: 14px;
}
</style>
