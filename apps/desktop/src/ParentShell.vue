<script setup lang="ts">
import { onMounted, ref, shallowRef } from "vue";
import ParentApp from "./ParentApp.vue";
import { createCloudSetup, type CloudSetup } from "./cloud/source";
import CloudPanel from "./components/cloud/CloudPanel.vue";
import LocalApprovalCard from "./components/cloud/LocalApprovalCard.vue";
import { trCloud } from "./i18n/trCloud";
import type { ParentSource } from "./parent/types";
import type { PairingSource } from "./pairing/types";

// P2.B — ebeveyn paneli: yerel süre kuralları (P2.A, değişmedi) + bulut hesabı.
// İki bölüm birbirinden bağımsızdır: oturum açmak yerel kural yazma yetkisi
// vermez, oturumu kapatmak yerel kuralları değiştirmez.
const props = defineProps<{ setup?: CloudSetup; source?: ParentSource; pairing?: PairingSource }>();

type Tab = keyof typeof trCloud.tabs;
const tab = ref<Tab>("rules");
const setup = shallowRef<CloudSetup | null>(props.setup ?? null);
onMounted(async () => {
  setup.value ??= await createCloudSetup();
});
const pairingProps = props.pairing ? { source: props.pairing } : {};
const parentProps = props.source ? { source: props.source } : {};
</script>

<template>
  <ParentApp v-bind="parentProps" :rules-visible="tab === 'rules'">
    <template #nav>
      <nav class="kd-ptabs" aria-label="Panel bölümleri">
        <button
          v-for="(label, id) in trCloud.tabs"
          :key="id"
          type="button"
          class="kd-ptab"
          :class="{ 'kd-ptab--active': tab === id }"
          :aria-pressed="tab === id"
          :data-testid="`ptab-${id}`"
          @click="tab = id"
        >
          {{ label }}
        </button>
      </nav>
    </template>
    <main v-if="setup" v-show="tab !== 'rules'" class="kd-cloud-main" data-testid="cloud-main">
      <!-- Oturumdan bağımsız: anahtar başka bir cihazdaki hesapta görünebilir. -->
      <LocalApprovalCard v-if="tab === 'devices'" v-bind="pairingProps" />
      <CloudPanel
        v-if="setup.state === 'ready'"
        :source="setup.source"
        :view="tab === 'devices' ? 'devices' : 'family'"
      />
      <p v-else class="kd-cloud-msg kd-cloud-msg--warning" data-testid="cloud-off">
        {{ setup.state === "unconfigured" ? trCloud.unconfigured : trCloud.misconfigured }}
      </p>
    </main>
  </ParentApp>
</template>

<style scoped>
.kd-ptabs {
  margin-left: auto;
  display: flex;
  flex-wrap: wrap;
  gap: 4px;
  padding: 4px;
  border-radius: 999px;
  background: var(--kd-surface-2);
}
.kd-ptab {
  border: 0;
  background: transparent;
  color: var(--kd-ink-2);
  font-weight: 600;
  font-size: 14px;
  padding: 6px 14px;
  border-radius: 999px;
}
.kd-ptab--active {
  background: var(--kd-surface);
  color: var(--kd-primary-text);
  box-shadow: 0 1px 2px rgba(26, 32, 51, 0.08);
}
</style>
