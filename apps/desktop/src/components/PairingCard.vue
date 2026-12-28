<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { formatCode } from "../cloud/model";
import { trPairing as t } from "../i18n/trPairing";
import { pairingUri, qrPath } from "../pairing/qr";
import { createPairingSource } from "../pairing/source";
import type { PairingSource, PairingStatus } from "../pairing/types";

// Yalnız sekme açıkken bağlanır; bu yüzden sorgu da yalnız o zaman yapılır.
const props = withDefaults(defineProps<{ source?: PairingSource }>(), {
  source: () => createPairingSource(),
});
const POLL_MS = 3000;
const REFUSALS = ["account_not_supported", "account_unverified", "recovery_open"];

const status = shallowRef<PairingStatus | null>(null);
const error = ref<string | null>(null);
const busy = ref(false);
/** Son isteğin reddi; sonraki istek ya da durum değişikliğine kadar kalır. */
const refused = ref<string | null>(null);
const receivedAt = ref(0);
const now = ref(Date.now());

let stopped = false;
let latest = 0;
async function call(op: () => Promise<PairingStatus>) {
  const mine = ++latest;
  try {
    const s = await op();
    // Geç gelen eski yanıt yenisinin üzerine yazmaz.
    if (stopped || mine !== latest) return;
    status.value = s;
    receivedAt.value = now.value = Date.now();
    error.value = s.request_result === "throttled" ? "throttled" : null;
  } catch (e) {
    if (!stopped && mine === latest) error.value = typeof e === "string" ? e : "unknown";
  }
}
async function act(op: () => Promise<PairingStatus>) {
  busy.value = true;
  refused.value = null;
  await call(op);
  const r = status.value?.request_result;
  if (error.value === null && r != null && REFUSALS.includes(r)) refused.value = r;
  busy.value = false;
}
let poll: ReturnType<typeof setInterval> | undefined;
let clock: ReturnType<typeof setInterval> | undefined;
onMounted(() => {
  void call(() => props.source.status());
  poll = setInterval(() => {
    if (!busy.value) void call(() => props.source.status());
  }, POLL_MS);
  clock = setInterval(() => (now.value = Date.now()), 1000);
});
onBeforeUnmount(() => {
  stopped = true;
  clearInterval(poll);
  clearInterval(clock);
});

const left = computed(() => {
  const s = status.value?.expires_in_secs;
  return s == null ? 0 : Math.max(0, s - Math.floor((now.value - receivedAt.value) / 1000));
});
const code = computed(() =>
  status.value?.phase === "PENDING" && left.value > 0 ? (status.value.code ?? null) : null,
);
const qr = computed(() => (code.value === null ? null : qrPath(pairingUri(code.value))));
const waiting = computed(() => ["PENDING", "CLAIMED"].includes(status.value?.phase ?? ""));
const problem = computed(() => {
  const c = error.value ?? refused.value ?? status.value?.detail;
  return c == null ? null : (t.detail[c] ?? t.problem);
});
const previous = computed(() =>
  status.value?.phase === "UNPAIRED" ? (t.result[status.value.last_result ?? ""] ?? null) : null,
);
const recovery = computed(() => status.value?.recovery ?? null);
const recoveryResult = computed(() =>
  recovery.value ? null : (t.recovery.result[status.value?.recovery_result ?? ""] ?? null),
);
const lastSync = computed(() => {
  const ms = status.value?.last_sync_ms;
  return ms == null
    ? t.notYet
    : new Date(ms).toLocaleString("tr-TR", { dateStyle: "medium", timeStyle: "short" });
});
</script>

<template>
  <section class="kd-card kd-cloud-sec kd-pairing" aria-labelledby="pairing-title">
    <h2 id="pairing-title">{{ t.heading }}</h2>
    <p v-if="source.kind === 'demo'" class="kd-cloud-demo" data-testid="pairing-demo">
      {{ t.demo }}
    </p>
    <p
      v-if="problem"
      class="kd-cloud-msg kd-cloud-msg--warning"
      role="status"
      data-testid="problem"
    >
      {{ problem }}
    </p>
    <p v-if="!status && !error" class="kd-cloud-muted">{{ t.loading }}</p>
    <template v-if="status">
      <p v-if="previous" class="kd-cloud-msg" data-testid="pairing-result">{{ previous }}</p>
      <p :data-phase="status.phase" data-testid="pairing-phase">{{ t.phase[status.phase] }}</p>

      <div v-if="code && qr" class="kd-pairing__code">
        <svg
          class="kd-pairing__qr"
          :viewBox="`-4 -4 ${qr.size + 8} ${qr.size + 8}`"
          role="img"
          :aria-label="t.qr"
          shape-rendering="crispEdges"
          data-testid="pairing-qr"
        >
          <rect x="-4" y="-4" :width="qr.size + 8" :height="qr.size + 8" fill="#fff" />
          <path :d="qr.d" fill="#000" />
        </svg>
        <div>
          <span class="kd-cloud-muted">{{ t.code }}</span>
          <strong class="kd-pairing__text" data-testid="pairing-code">{{
            formatCode(code)
          }}</strong>
          <span class="kd-cloud-muted" data-testid="pairing-left">{{ t.left(left) }}</span>
        </div>
      </div>
      <p v-else-if="status.phase === 'PENDING'" class="kd-cloud-msg" data-testid="pairing-nocode">
        {{ left > 0 ? t.noCode : t.expired }}
      </p>

      <template v-if="status.phase === 'CLAIMED'">
        <p data-testid="pairing-step">
          {{ status.locally_approved ? t.waitParent : t.waitLocal }}
        </p>
        <p v-if="status.owner_hint" class="kd-cloud-msg" data-testid="pairing-owner">
          {{ t.owner(status.owner_hint) }}<br />{{ t.ownerWarning }}
        </p>
      </template>

      <p v-if="(waiting || recovery) && status.check_number">
        {{ t.check }}:
        <strong class="kd-pairing__check" data-testid="pairing-check"
          >{{ status.check_number.slice(0, 3) }} {{ status.check_number.slice(3) }}</strong
        >
        <span class="kd-cloud-muted"> — {{ t.checkHint }}</span>
      </p>

      <dl v-if="status.phase === 'PAIRED'" class="kd-pairing__facts" data-testid="pairing-facts">
        <dt>{{ t.family }}</dt>
        <dd>{{ status.family_name }}</dd>
        <dt>{{ t.child }}</dt>
        <dd>{{ status.child_name }}</dd>
        <dt>{{ t.device }}</dt>
        <dd>{{ status.device_name }}</dd>
        <dt>{{ t.lastSync }}</dt>
        <dd>{{ lastSync }}</dd>
      </dl>

      <details
        v-if="status.phase === 'PAIRED'"
        class="kd-pairing__recovery"
        :open="recovery !== null || recoveryResult !== null"
        data-testid="recovery"
      >
        <summary>{{ t.recovery.summary }}</summary>
        <p>{{ t.recovery.intro }}</p>
        <p v-if="recoveryResult" class="kd-cloud-msg" data-testid="recovery-result">
          {{ recoveryResult }}
        </p>
        <template v-if="recovery">
          <p data-testid="recovery-phase">{{ t.recovery.phase[recovery.phase] }}</p>
          <p v-if="recovery.code">
            {{ t.recovery.code }}:
            <strong class="kd-pairing__check" data-testid="recovery-code">{{
              formatCode(recovery.code)
            }}</strong>
          </p>
          <p v-if="recovery.owner_hint" class="kd-cloud-msg">{{ t.owner(recovery.owner_hint) }}</p>
        </template>
        <button
          v-if="recovery === null || recovery.phase === 'PENDING'"
          type="button"
          class="btn btn-outline-secondary"
          :disabled="busy"
          data-testid="recovery-start"
          @click="act(() => source.startRecovery())"
        >
          {{ recovery ? t.recovery.renew : t.recovery.start }}
        </button>
      </details>

      <div class="kd-pairing__actions">
        <button
          v-if="status.phase === 'UNPAIRED' || status.phase === 'PENDING'"
          type="button"
          class="btn"
          :class="code ? 'btn-outline-secondary' : 'btn-primary'"
          :disabled="busy"
          data-testid="pairing-start"
          @click="act(() => source.start())"
        >
          {{ status.phase === "PENDING" ? t.renew : t.start }}
        </button>
        <button
          v-if="waiting"
          type="button"
          class="btn btn-outline-secondary"
          :disabled="busy"
          data-testid="pairing-cancel"
          @click="act(() => source.cancel())"
        >
          {{ t.cancel }}
        </button>
      </div>
    </template>
  </section>
</template>

<style scoped>
.kd-pairing {
  max-width: 640px;
}
.kd-pairing p {
  margin: 0;
}
.kd-pairing__code {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 20px;
}
.kd-pairing__code > div {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.kd-pairing__qr {
  width: 200px;
  height: 200px;
  border-radius: 12px;
}
.kd-pairing__text {
  font-size: 32px;
  letter-spacing: 3px;
  white-space: nowrap;
}
.kd-pairing__check {
  font-size: 22px;
  letter-spacing: 2px;
}
.kd-pairing__facts {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 6px 16px;
  margin: 0;
}
.kd-pairing__facts dt {
  font-weight: 500;
  color: var(--kd-ink-3);
}
.kd-pairing__facts dd {
  margin: 0;
  font-weight: 700;
  overflow-wrap: anywhere;
}
.kd-pairing__recovery > * + * {
  margin-top: 10px;
}
.kd-pairing__recovery summary {
  font-weight: 600;
  color: var(--kd-ink-2);
}
.kd-pairing__actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}
</style>
