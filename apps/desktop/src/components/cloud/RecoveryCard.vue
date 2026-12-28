<script setup lang="ts">
import { reactive, ref } from "vue";
import { formatKey, parseKey, parsePairingCode } from "../../cloud/model";
import type { CloudSource, Recovery } from "../../cloud/types";
import { trCloud } from "../../i18n/trCloud";

// P2.C (ADR-0020): sahiplik kurtarma başvurusu. Kod yalnız başvuru açar; bağ
// ancak kurtarma anahtarıyla, mevcut sahibin kaldırmasıyla ya da yetkili kararla
// kapanır. Hiçbir yol cihazı bu hesaba kendiliğinden vermez.
const props = defineProps<{
  source: CloudSource;
  mine: Recovery[];
  busy: boolean;
  run: (op: () => Promise<void>, done: string) => Promise<boolean>;
}>();
const t = trCloud;

const code = ref("");
const invalid = ref<string | null>(null);
const approvalKeys = reactive<Record<string, string>>({});
const typed = reactive<Record<string, string>>({});
const isOpen = (r: Recovery) => r.status === "claimed" || r.status === "reviewing";

async function claim() {
  const parsed = parsePairingCode(code.value);
  invalid.value = parsed === null ? t.errors.invalid_code : null;
  if (parsed === null) return;
  const opened = await props.run(async () => {
    const c = await props.source.claimRecovery(parsed);
    approvalKeys[c.requestId] = c.approvalKey;
  }, t.recovery.claimed);
  if (opened) code.value = "";
}
async function useKey(r: Recovery) {
  const key = parseKey(typed[r.id] ?? "", 20);
  invalid.value = key === null ? t.recovery.invalidKey : null;
  if (key === null) return;
  await props.run(() => props.source.recoverWithKey(r.id, key), t.recovery.released);
  typed[r.id] = "";
}
</script>

<template>
  <section class="kd-card kd-cloud-sec" aria-labelledby="rec-title" data-testid="recovery-card">
    <h2 id="rec-title">{{ t.recovery.heading }}</h2>
    <p class="kd-cloud-muted">{{ t.recovery.intro }}</p>
    <p
      v-if="invalid"
      class="kd-cloud-msg kd-cloud-msg--warning"
      role="alert"
      data-testid="recovery-invalid"
    >
      {{ invalid }}
    </p>
    <form class="kd-cloud-row" novalidate @submit.prevent="claim">
      <label>
        <span>{{ t.recovery.code }}</span>
        <input
          v-model="code"
          class="form-control"
          maxlength="16"
          autocomplete="off"
          spellcheck="false"
          placeholder="XXXX-XXXX"
          data-testid="recovery-claim-code"
        />
      </label>
      <button class="btn btn-outline-secondary" :disabled="busy" data-testid="recovery-claim">
        {{ t.recovery.submit }}
      </button>
    </form>
    <template v-if="mine.length > 0">
      <h3 class="kd-rec__sub">{{ t.recovery.mine }}</h3>
      <div v-for="r in mine" :key="r.id" class="kd-cloud-item" data-testid="recovery-item">
        <p class="kd-cloud-strong">
          {{ new Date(r.createdAt).toLocaleString("tr-TR", { dateStyle: "medium" }) }} ·
          <span data-testid="recovery-status">{{ t.recovery.status[r.status] }}</span>
        </p>
        <template v-if="isOpen(r)">
          <p>
            {{ t.pair.checkNumber }}:
            <strong>{{ r.checkNumber.slice(0, 3) }} {{ r.checkNumber.slice(3) }}</strong>
          </p>
          <template v-if="r.status === 'claimed' && approvalKeys[r.id]">
            <p>
              {{ t.keys.approval }}:
              <strong class="kd-rec__key" data-testid="recovery-approval-key">{{
                formatKey(approvalKeys[r.id] ?? "")
              }}</strong>
            </p>
            <p class="kd-cloud-muted">{{ t.keys.approvalHint }} {{ t.keys.once }}</p>
          </template>
          <form
            v-if="r.status === 'reviewing'"
            class="kd-cloud-row"
            novalidate
            @submit.prevent="useKey(r)"
          >
            <label>
              <span>{{ t.recovery.key }}</span>
              <input
                v-model="typed[r.id]"
                class="form-control"
                maxlength="40"
                autocomplete="off"
                spellcheck="false"
                data-testid="recovery-key-input"
              />
            </label>
            <button class="btn btn-primary" :disabled="busy" data-testid="recovery-key-submit">
              {{ t.recovery.useKey }}
            </button>
          </form>
          <button
            type="button"
            class="btn btn-sm btn-outline-secondary align-self-start"
            :disabled="busy"
            data-testid="recovery-withdraw"
            @click="run(() => source.withdrawRecovery(r.id), t.recovery.withdrawn)"
          >
            {{ t.recovery.withdraw }}
          </button>
        </template>
      </div>
    </template>
    <p class="kd-cloud-muted" data-testid="recovery-support">{{ t.recovery.support }}</p>
  </section>
</template>

<style scoped>
.kd-rec__sub {
  font-size: 16px;
  margin: 0;
}
.kd-rec__key {
  font-size: 18px;
  letter-spacing: 1px;
  overflow-wrap: anywhere;
  user-select: all;
}
</style>
