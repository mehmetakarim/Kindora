<script setup lang="ts">
import { reactive, ref } from "vue";
import type { Tone } from "../../agent/presentation";
import {
  cleanName,
  connection,
  formatKey,
  parsePairingCode,
  type Connection,
} from "../../cloud/model";
import type {
  CloudSource,
  Device,
  Family,
  PendingPairing,
  RecoveryNotice,
} from "../../cloud/types";
import { trCloud } from "../../i18n/trCloud";
import KdStatusChip from "../KdStatusChip.vue";

const props = defineProps<{
  source: CloudSource;
  family: Family | null;
  busy: boolean;
  now: number;
  notices: RecoveryNotice[];
  run: (op: () => Promise<void>, done: string) => Promise<boolean>;
}>();
const t = trCloud;

const code = ref("");
const invalid = ref<string | null>(null);
const removing = ref<string | null>(null);
// Bir kez gösterilen anahtarlar yalnız bu ekranın belleğindedir; oturum
// kapanınca bileşenle birlikte silinir.
const approvalKeys = reactive<Record<string, string>>({});
const recoveryKey = ref<string | null>(null);
/** İstek kimliği → ebeveynin seçimi. Çocuk kendiliğinden seçilmez. */
const choices = reactive<Record<string, { child: string; name: string }>>({});
function choice(p: PendingPairing) {
  return (choices[p.id] ??= { child: "", name: p.deviceName });
}

const tones: Record<Connection, Tone> = {
  connected: "success",
  offline: "warning",
  never: "neutral",
  revoked: "neutral",
};
const childOf = (f: Family, d: Device) => f.children.find((c) => c.id === d.childId)?.name ?? "—";
const when = (ms: number) =>
  new Date(ms).toLocaleString("tr-TR", { dateStyle: "medium", timeStyle: "short" });

async function claim(familyId: string) {
  const parsed = parsePairingCode(code.value);
  invalid.value = parsed === null ? t.errors.invalid_code : null;
  if (parsed === null) return;
  const claimed = await props.run(async () => {
    const c = await props.source.claimCode(familyId, parsed);
    approvalKeys[c.requestId] = c.approvalKey;
  }, t.pair.claimed);
  if (claimed) code.value = "";
}
async function approve(p: PendingPairing) {
  const { child, name } = choice(p);
  const clean = cleanName(name);
  if (child === "") invalid.value = t.pair.chooseChild;
  else if (clean === null) invalid.value = t.errors.invalid_name;
  else {
    invalid.value = null;
    await props.run(async () => {
      recoveryKey.value = await props.source.approvePairing(p.id, child, clean);
    }, t.pair.approved);
  }
}
async function rotate(id: string) {
  await props.run(async () => {
    recoveryKey.value = await props.source.rotateRecoveryKey(id);
  }, t.devices.rotated);
}
const noticeFor = (d: Device) =>
  d.status === "active" ? props.notices.find((n) => n.deviceId === d.id) : undefined;
async function remove(id: string) {
  removing.value = null;
  await props.run(() => props.source.revokeDevice(id), t.devices.removed);
}
</script>

<template>
  <section
    v-if="!family || family.children.length === 0"
    class="kd-card kd-cloud-sec"
    data-testid="need-family"
  >
    <h2>{{ t.devices.heading }}</h2>
    <p class="kd-cloud-muted">{{ t.devices.needFamily }}</p>
  </section>
  <template v-else>
    <p v-if="invalid" class="kd-cloud-msg kd-cloud-msg--warning" role="alert" data-testid="invalid">
      {{ invalid }}
    </p>
    <section v-if="recoveryKey" class="kd-card kd-cloud-sec" data-testid="recovery-key">
      <h2>{{ t.keys.recovery }}</h2>
      <p>
        <strong class="kd-key">{{ formatKey(recoveryKey) }}</strong>
      </p>
      <p class="kd-cloud-msg kd-cloud-msg--warning">{{ t.keys.recoveryHint }} {{ t.keys.once }}</p>
      <button
        type="button"
        class="btn btn-primary align-self-start"
        data-testid="recovery-key-saved"
        @click="recoveryKey = null"
      >
        {{ t.keys.saved }}
      </button>
    </section>
    <section
      v-if="family.pending.length > 0"
      class="kd-card kd-cloud-sec"
      aria-labelledby="pend-title"
      data-testid="pending"
    >
      <h2 id="pend-title">{{ t.pair.pending }}</h2>
      <div v-for="p in family.pending" :key="p.id" class="kd-cloud-item">
        <p class="kd-cloud-strong">{{ p.deviceName }}</p>
        <p>
          {{ t.pair.checkNumber }}:
          <strong class="kd-check-number" data-testid="check-number"
            >{{ p.checkNumber.slice(0, 3) }} {{ p.checkNumber.slice(3) }}</strong
          >
        </p>
        <p class="kd-cloud-msg kd-cloud-msg--warning">{{ t.pair.compare }}</p>
        <p v-if="p.locallyApproved" data-testid="local-done">{{ t.pair.localDone }}</p>
        <template v-else>
          <p data-testid="local-wait">{{ t.pair.waitLocal }}</p>
          <template v-if="approvalKeys[p.id]">
            <p>
              {{ t.keys.approval }}:
              <strong class="kd-key" data-testid="approval-key">{{
                formatKey(approvalKeys[p.id] ?? "")
              }}</strong>
            </p>
            <p class="kd-cloud-muted">{{ t.keys.approvalHint }} {{ t.keys.once }}</p>
          </template>
        </template>
        <form class="kd-cloud-row" novalidate @submit.prevent="approve(p)">
          <label>
            <span>{{ t.pair.deviceName }}</span>
            <input v-model="choice(p).name" class="form-control" maxlength="60" />
          </label>
          <label>
            <span>{{ t.devices.child }}</span>
            <select v-model="choice(p).child" class="form-select" data-testid="pair-child">
              <option value="" disabled>{{ t.pair.chooseChild }}</option>
              <option v-for="c in family.children" :key="c.id" :value="c.id">{{ c.name }}</option>
            </select>
          </label>
          <button
            class="btn btn-primary"
            :disabled="busy || !p.locallyApproved"
            data-testid="approve"
          >
            {{ t.pair.approve }}
          </button>
          <button
            type="button"
            class="btn btn-outline-secondary"
            :disabled="busy"
            data-testid="reject"
            @click="run(() => source.rejectPairing(p.id), t.pair.rejected)"
          >
            {{ t.pair.reject }}
          </button>
        </form>
      </div>
    </section>

    <section class="kd-card kd-cloud-sec" aria-labelledby="dev-title" data-testid="devices">
      <h2 id="dev-title">{{ t.devices.heading }}</h2>
      <p v-if="family.devices.length === 0" class="kd-cloud-muted">{{ t.devices.none }}</p>
      <ul v-else class="kd-cloud-list">
        <li v-for="d in family.devices" :key="d.id" data-testid="device">
          <div class="kd-cloud-grow">
            <span class="kd-cloud-strong">{{ d.name }}</span>
            <span class="kd-cloud-muted">
              {{ t.devices.child }}: {{ childOf(family, d) }}
              <template v-if="d.lastSeenAt !== null">
                · {{ t.devices.lastSeen }}: {{ when(d.lastSeenAt) }}</template
              >
            </span>
          </div>
          <KdStatusChip
            :tone="tones[connection(d, now)]"
            :label="t.devices.connection[connection(d, now)]"
            data-testid="connection"
          />
          <button
            v-if="d.status === 'active'"
            type="button"
            class="btn btn-sm btn-outline-secondary"
            :disabled="busy"
            data-testid="rotate"
            @click="rotate(d.id)"
          >
            {{ t.devices.rotate }}
          </button>
          <button
            v-if="d.status === 'active' && removing !== d.id"
            type="button"
            class="btn btn-sm btn-outline-secondary"
            :disabled="busy"
            data-testid="remove"
            @click="removing = d.id"
          >
            {{ t.devices.remove }}
          </button>
          <div v-if="noticeFor(d)" class="kd-cloud-confirm" role="alert" data-testid="notice">
            <p>{{ t.devices.notice }}</p>
            <span v-if="noticeFor(d)?.objected">{{ t.devices.objected }}</span>
            <button
              v-else
              type="button"
              class="btn btn-sm btn-primary"
              :disabled="busy"
              data-testid="object"
              @click="run(() => source.objectRecovery(noticeFor(d)?.id ?? ''), t.devices.objected)"
            >
              {{ t.devices.object }}
            </button>
          </div>
          <div v-if="removing === d.id" class="kd-cloud-confirm" role="alertdialog">
            <p>{{ t.devices.removeAsk }}</p>
            <button
              type="button"
              class="btn btn-sm btn-primary"
              data-testid="remove-yes"
              @click="remove(d.id)"
            >
              {{ t.devices.removeYes }}
            </button>
            <button type="button" class="btn btn-sm btn-outline-secondary" @click="removing = null">
              {{ t.children.cancel }}
            </button>
          </div>
        </li>
      </ul>
      <p class="kd-cloud-muted">{{ t.devices.notRemote }}</p>
    </section>

    <section class="kd-card kd-cloud-sec" aria-labelledby="pair-title" data-testid="pair">
      <h2 id="pair-title">{{ t.pair.heading }}</h2>
      <p class="kd-cloud-muted">{{ t.pair.intro }}</p>
      <form class="kd-cloud-row" novalidate @submit.prevent="claim(family.id)">
        <label>
          <span>{{ t.pair.code }}</span>
          <input
            v-model="code"
            class="form-control kd-code-input"
            maxlength="64"
            autocomplete="off"
            spellcheck="false"
            placeholder="XXXX-XXXX"
            data-testid="pair-code"
          />
        </label>
        <button class="btn btn-primary" :disabled="busy" data-testid="pair-submit">
          {{ t.pair.submit }}
        </button>
      </form>
    </section>
  </template>
</template>

<style scoped>
.kd-check-number {
  font-size: 24px;
  letter-spacing: 2px;
}
.kd-key {
  font-size: 18px;
  letter-spacing: 1px;
  overflow-wrap: anywhere;
  user-select: all;
}
.kd-code-input {
  text-transform: uppercase;
  letter-spacing: 1px;
}
</style>
