<script setup lang="ts">
import type { CloudSource } from "../../cloud/types";
import { errorText, useCloud } from "../../cloud/useCloud";
import { trCloud } from "../../i18n/trCloud";
import AuthCard from "./AuthCard.vue";
import DevicesView from "./DevicesView.vue";
import FamilyView from "./FamilyView.vue";
import RecoveryCard from "./RecoveryCard.vue";

const props = defineProps<{ source: CloudSource; view: "family" | "devices" }>();
const c = useCloud(props.source);
const { email, families, family, recoveries, selectedId, busy, message, loadError, now } = c;
</script>

<template>
  <div class="kd-cloud">
    <p v-if="source.kind === 'demo'" class="kd-cloud-demo" role="note" data-testid="cloud-demo">
      {{ trCloud.demo }}
    </p>
    <AuthCard v-if="email === null" :source="source" :notice="message?.text ?? null" />
    <template v-else>
      <div class="kd-cloud-account">
        <span data-testid="account">{{ trCloud.auth.signedIn }} {{ email }}</span>
        <span v-if="source.kind === 'live'" class="kd-cloud-live" data-testid="cloud-live">{{
          trCloud.live
        }}</span>
        <label v-if="families && families.length > 1">
          <span class="visually-hidden">{{ trCloud.family.select }}</span>
          <select
            class="form-select form-select-sm"
            :value="family?.id"
            data-testid="family-select"
            @change="selectedId = ($event.target as HTMLSelectElement).value"
          >
            <option v-for="f in families" :key="f.id" :value="f.id">{{ f.name }}</option>
          </select>
        </label>
        <button
          type="button"
          class="btn btn-sm btn-outline-secondary"
          data-testid="sign-out"
          @click="source.signOut()"
        >
          {{ trCloud.auth.signOut }}
        </button>
      </div>
      <p
        v-if="message"
        class="kd-cloud-msg"
        :class="`kd-cloud-msg--${message.tone}`"
        role="status"
        data-testid="cloud-message"
      >
        {{ message.text }}
      </p>
      <p
        v-if="loadError"
        class="kd-cloud-msg kd-cloud-msg--warning"
        role="alert"
        data-testid="cloud-load-error"
      >
        {{ families ? trCloud.stale : errorText(loadError) }}
        <button type="button" class="btn btn-sm btn-outline-secondary" @click="c.load">
          {{ trCloud.retry }}
        </button>
      </p>
      <p v-if="!families && !loadError" class="kd-cloud-muted">{{ trCloud.loading }}</p>
      <template v-if="families">
        <FamilyView
          v-if="view === 'family'"
          :source="source"
          :family="family"
          :busy="busy"
          :run="c.run"
        />
        <template v-else>
          <DevicesView
            :source="source"
            :family="family"
            :busy="busy"
            :now="now"
            :notices="recoveries.notices"
            :run="c.run"
          />
          <!-- Aile kurmamış ebeveyn de başvurabilir. -->
          <RecoveryCard :source="source" :mine="recoveries.mine" :busy="busy" :run="c.run" />
        </template>
      </template>
    </template>
  </div>
</template>
