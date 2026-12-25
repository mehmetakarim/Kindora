<script setup lang="ts">
import { PhPlus, PhTrash } from "@phosphor-icons/vue";
import { MAX_RANGES_PER_DAY, type RangeDraft } from "../../parent/model";
import { trParent } from "../../i18n/trParent";

// İzinli saat aralıkları düzenleyicisi. Sıra ve çakışma burada denetlenmez;
// agent'ın önizlemesi doğrular.
const props = defineProps<{ modelValue: RangeDraft[]; id: string; disabled?: boolean }>();
const emit = defineEmits<{ "update:modelValue": [value: RangeDraft[]] }>();

function update(index: number, key: keyof RangeDraft, e: Event) {
  const value = (e.target as HTMLInputElement).value;
  emit(
    "update:modelValue",
    props.modelValue.map((r, i) => (i === index ? { ...r, [key]: value } : r)),
  );
}
function add() {
  const last = props.modelValue[props.modelValue.length - 1];
  // Yeni aralık bir öncekinin bitişinden başlar; ilk aralık için yaygın bir öneri.
  const start = last ? last.end : "16:00";
  const end = last ? "24:00" : "20:00";
  emit("update:modelValue", [...props.modelValue, { start, end }]);
}
function remove(index: number) {
  emit(
    "update:modelValue",
    props.modelValue.filter((_, i) => i !== index),
  );
}
</script>

<template>
  <div class="kd-ranges" :data-testid="id">
    <p v-if="modelValue.length === 0" class="kd-ranges__empty" :data-testid="`${id}-empty`">
      {{ trParent.hours.none }}
    </p>
    <div v-for="(r, i) in modelValue" :key="i" class="kd-ranges__row">
      <label class="kd-ranges__field">
        <span>{{ trParent.hours.start }}</span>
        <input
          class="form-control"
          type="time"
          :value="r.start"
          :disabled="disabled"
          :data-testid="`${id}-${i}-start`"
          @change="update(i, 'start', $event)"
        />
      </label>
      <label class="kd-ranges__field">
        <span>{{ trParent.hours.end }}</span>
        <!-- "24:00" saat girişinde gösterilemez; metin kutusu kullanılır. -->
        <input
          class="form-control"
          type="text"
          inputmode="numeric"
          maxlength="5"
          placeholder="20:00"
          :value="r.end"
          :disabled="disabled"
          :data-testid="`${id}-${i}-end`"
          @change="update(i, 'end', $event)"
        />
      </label>
      <button
        type="button"
        class="btn btn-sm btn-outline-secondary kd-ranges__remove"
        :disabled="disabled"
        :aria-label="trParent.hours.remove"
        :title="trParent.hours.remove"
        :data-testid="`${id}-${i}-remove`"
        @click="remove(i)"
      >
        <PhTrash :size="16" weight="bold" aria-hidden="true" />
      </button>
    </div>
    <button
      v-if="modelValue.length < MAX_RANGES_PER_DAY"
      type="button"
      class="btn btn-sm btn-outline-primary kd-ranges__add"
      :disabled="disabled"
      :data-testid="`${id}-add`"
      @click="add"
    >
      <PhPlus :size="14" weight="bold" aria-hidden="true" />
      {{ trParent.hours.add }}
    </button>
    <p v-else class="kd-ranges__hint">{{ trParent.hours.max }}</p>
  </div>
</template>

<style scoped>
.kd-ranges {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}
.kd-ranges__row {
  display: flex;
  align-items: flex-end;
  gap: 10px;
  flex-wrap: wrap;
}
.kd-ranges__field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 13px;
  color: var(--kd-ink-2);
}
.kd-ranges__field input {
  width: 124px;
}
.kd-ranges__remove {
  display: inline-flex;
  align-items: center;
  height: 38px;
}
.kd-ranges__add {
  align-self: flex-start;
  display: inline-flex;
  align-items: center;
  gap: 6px;
}
.kd-ranges__empty,
.kd-ranges__hint {
  margin: 0;
  font-size: 14px;
  color: var(--kd-ink-2);
}
</style>
