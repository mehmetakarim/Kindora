<script setup lang="ts">
import { computed, ref } from "vue";
import { cleanName, passwordOk } from "../../cloud/model";
import type { CloudSource } from "../../cloud/types";
import { errorCode, errorText } from "../../cloud/useCloud";
import { trCloud } from "../../i18n/trCloud";

const props = defineProps<{ source: CloudSource; notice: string | null }>();
const t = trCloud.auth;

type Step = "signIn" | "signUp" | "confirm" | "reset" | "newPassword";
const step = ref<Step>("signIn");
const email = ref("");
const password = ref("");
const name = ref("");
const code = ref("");
const busy = ref(false);
const error = ref<string | null>(null);
const info = ref<string | null>(null);

const title = computed(
  () =>
    ({
      signIn: t.signIn,
      signUp: t.signUp,
      confirm: t.confirm,
      reset: t.resetTitle,
      newPassword: t.resetTitle,
    })[step.value],
);
const button = computed(
  () =>
    ({
      signIn: t.signIn,
      signUp: t.signUp,
      confirm: t.confirm,
      reset: t.sendCode,
      newPassword: t.setPassword,
    })[step.value],
);
const needsPassword = computed(() => ["signIn", "signUp", "newPassword"].includes(step.value));
const needsCode = computed(() => step.value === "confirm" || step.value === "newPassword");

async function go(next: Step) {
  if (step.value === "newPassword") await props.source.abandonReset();
  step.value = next;
  password.value = "";
  code.value = "";
  error.value = null;
  info.value = null;
}

async function attempt(op: () => Promise<void>): Promise<string | null> {
  busy.value = true;
  error.value = null;
  try {
    await op();
    return null;
  } catch (e) {
    const c = errorCode(e);
    error.value = errorText(c);
    return c;
  } finally {
    busy.value = false;
  }
}

async function submit() {
  if (busy.value) return;
  const address = email.value.trim();
  const secret = password.value;
  const token = code.value.replace(/\s/g, "");
  const s = props.source;
  if (!/^\S+@\S+$/.test(address) || (needsCode.value && !/^\d{6}$/.test(token))) {
    error.value = trCloud.errors.invalid_input;
    return;
  }
  if ((step.value === "signUp" || step.value === "newPassword") && !passwordOk(secret)) {
    error.value = trCloud.errors.weak_password;
    return;
  }
  switch (step.value) {
    case "signIn": {
      const failed = await attempt(() => s.signIn(address, secret));
      password.value = "";
      if (failed === "email_not_confirmed") {
        await go("confirm");
        error.value = trCloud.errors.email_not_confirmed;
      }
      break;
    }
    case "signUp": {
      const display = cleanName(name.value);
      if (display === null) {
        error.value = trCloud.errors.invalid_name;
        return;
      }
      if ((await attempt(() => s.signUp(address, secret, display))) === null) {
        await go("confirm");
        info.value = t.signUpSent;
      }
      break;
    }
    case "confirm":
      await attempt(() => s.confirmSignUp(address, token));
      break;
    case "reset":
      if ((await attempt(() => s.requestReset(address))) === null) {
        await go("newPassword");
        info.value = t.resetSent;
      }
      break;
    case "newPassword":
      await attempt(() => s.completeReset(address, token, secret));
      password.value = "";
      break;
  }
}

async function resend() {
  if ((await attempt(() => props.source.resendSignUp(email.value.trim()))) === null) {
    info.value = t.signUpSent;
  }
}
</script>

<template>
  <section class="kd-card kd-cloud-sec kd-auth" aria-labelledby="auth-title" data-testid="auth">
    <h2 id="auth-title">{{ title }}</h2>
    <p v-if="notice" class="kd-cloud-msg kd-cloud-msg--warning" role="status">{{ notice }}</p>
    <p v-if="info" class="kd-cloud-msg" role="status" data-testid="auth-info">{{ info }}</p>
    <form novalidate class="kd-auth__form" @submit.prevent="submit">
      <label v-if="step === 'signUp'">
        <span>{{ t.name }}</span>
        <input v-model="name" class="form-control" maxlength="60" data-testid="auth-name" />
      </label>
      <label>
        <span>{{ t.email }}</span>
        <input
          v-model="email"
          class="form-control"
          type="email"
          autocomplete="off"
          :readonly="needsCode"
          data-testid="auth-email"
        />
      </label>
      <label v-if="needsCode">
        <span>{{ t.code }}</span>
        <input
          v-model="code"
          class="form-control"
          inputmode="numeric"
          autocomplete="one-time-code"
          maxlength="8"
          data-testid="auth-code"
        />
      </label>
      <label v-if="needsPassword">
        <span>{{ step === "newPassword" ? t.newPassword : t.password }}</span>
        <input
          v-model="password"
          class="form-control"
          type="password"
          autocomplete="off"
          data-testid="auth-password"
        />
        <small v-if="step !== 'signIn'">{{ t.passwordHint }}</small>
      </label>
      <p
        v-if="error"
        class="kd-cloud-msg kd-cloud-msg--warning"
        role="alert"
        data-testid="auth-error"
      >
        {{ error }}
      </p>
      <button type="submit" class="btn btn-primary" :disabled="busy" data-testid="auth-submit">
        {{ button }}
      </button>
    </form>
    <div class="kd-auth__links">
      <template v-if="step === 'signIn'">
        <button type="button" class="btn btn-link" data-testid="to-sign-up" @click="go('signUp')">
          {{ t.signUp }}
        </button>
        <button type="button" class="btn btn-link" data-testid="to-reset" @click="go('reset')">
          {{ t.reset }}
        </button>
      </template>
      <template v-else>
        <button
          v-if="step === 'confirm'"
          type="button"
          class="btn btn-link"
          :disabled="busy"
          @click="resend"
        >
          {{ t.resend }}
        </button>
        <button type="button" class="btn btn-link" data-testid="to-sign-in" @click="go('signIn')">
          {{ t.back }}
        </button>
      </template>
    </div>
    <p class="kd-cloud-muted">{{ t.privacy }}</p>
  </section>
</template>

<style scoped>
.kd-auth {
  max-width: 480px;
}
.kd-auth__form {
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.kd-auth__form label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 14px;
  font-weight: 600;
}
.kd-auth__form small {
  font-weight: 400;
  color: var(--kd-ink-3);
}
.kd-auth__links {
  display: flex;
  flex-wrap: wrap;
  gap: 4px 12px;
}
.kd-auth__links .btn-link {
  padding: 4px 0;
}
</style>
