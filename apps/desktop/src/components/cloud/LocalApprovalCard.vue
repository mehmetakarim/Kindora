<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { parseKey } from "../../cloud/model";
import { trCloud } from "../../i18n/trCloud";
import { createPairingSource } from "../../pairing/source";
import type { PairingSource, PairingStatus } from "../../pairing/types";

// P2.C (ADR-0020): BU bilgisayardaki sahiplik onayı. Ekran yetki vermez: dosyayı
// yalnız yönetici yazabilir, anahtarı da yalnız sunucu doğrular. Sonuç agent'ın
// durumundan okunur; "yazıldı" onaylandı demek değildir.
const props = withDefaults(defineProps<{ source?: PairingSource }>(), {
  source: () => createPairingSource(),
});
const t = trCloud.local;
const POLL_MS = 3000;

const status = shallowRef<PairingStatus | null>(null);
const key = ref("");
const busy = ref(false);
const sent = ref(false);
const failure = ref<string | null>(null);

let stopped = false;
async function refresh() {
  try {
    const s = await props.source.status();
    if (!stopped) status.value = s;
  } catch {
    if (!stopped) status.value = null;
  }
}
let timer: ReturnType<typeof setInterval> | undefined;
onMounted(() => {
  void refresh();
  timer = setInterval(() => void refresh(), POLL_MS);
});
onBeforeUnmount(() => {
  stopped = true;
  clearInterval(timer);
});

const subject = computed<"pairing" | "recovery" | null>(() => {
  if (status.value?.phase === "CLAIMED") return "pairing";
  return status.value?.recovery?.phase === "CLAIMED" ? "recovery" : null;
});
const who = computed(
  () => status.value?.owner_hint ?? status.value?.recovery?.owner_hint ?? t.unknown,
);
const done = computed(() => status.value?.locally_approved === true);
const problem = computed(() => {
  const c = failure.value ?? status.value?.detail;
  return c == null ? null : (t.problems[c] ?? t.problem);
});

async function approve() {
  const check = status.value?.check_number;
  const parsed = parseKey(key.value, 16);
  sent.value = false;
  if (parsed === null) {
    failure.value = "invalid";
    return;
  }
  if (subject.value === null || check == null) return;
  busy.value = true;
  failure.value = null;
  try {
    await props.source.approve(subject.value, check, parsed);
    sent.value = true;
    key.value = "";
  } catch (e) {
    failure.value = typeof e === "string" ? e : "unknown";
  }
  busy.value = false;
}
</script>

<template>
  <section
    v-if="subject"
    class="kd-card kd-cloud-sec kd-local"
    aria-labelledby="local-title"
    data-testid="local-approval"
  >
    <h2 id="local-title">{{ t.heading }}</h2>
    <p class="kd-cloud-strong" data-testid="local-owner">{{ t[subject](who) }}</p>
    <p v-if="done" class="kd-cloud-msg kd-cloud-msg--success" data-testid="local-approved">
      {{ t.approved }}
    </p>
    <template v-else>
      <p class="kd-cloud-msg kd-cloud-msg--warning">{{ t.wrong }}</p>
      <p v-if="status?.check_number">
        {{ trCloud.pair.checkNumber }}:
        <strong>{{ status.check_number.slice(0, 3) }} {{ status.check_number.slice(3) }}</strong>
      </p>
      <p
        v-if="problem"
        class="kd-cloud-msg kd-cloud-msg--warning"
        role="alert"
        data-testid="local-problem"
      >
        {{ failure === "invalid" ? t.invalid : problem }}
      </p>
      <p v-else-if="sent" role="status" data-testid="local-sent">{{ t.sent }}</p>
      <form class="kd-cloud-row" novalidate @submit.prevent="approve">
        <label>
          <span>{{ t.key }}</span>
          <input
            v-model="key"
            class="form-control"
            maxlength="32"
            autocomplete="off"
            spellcheck="false"
            placeholder="XXXX-XXXX-XXXX-XXXX"
            data-testid="local-key"
          />
        </label>
        <button class="btn btn-primary" :disabled="busy" data-testid="local-submit">
          {{ t.submit }}
        </button>
      </form>
      <p class="kd-cloud-muted">{{ t.admin }}</p>
    </template>
  </section>
</template>

<style scoped>
.kd-local {
  margin-bottom: 16px;
}
</style>
