<script setup lang="ts">
import { ref } from "vue";
import { cleanName } from "../../cloud/model";
import type { CloudSource, Family } from "../../cloud/types";
import { trCloud } from "../../i18n/trCloud";

const props = defineProps<{
  source: CloudSource;
  family: Family | null;
  busy: boolean;
  run: (op: () => Promise<void>, done: string) => Promise<boolean>;
}>();
const t = trCloud;

const familyName = ref("");
const childName = ref("");
const editing = ref<string | null>(null);
const editName = ref("");
const invalid = ref(false);

function checked(input: string): string | null {
  const name = cleanName(input);
  invalid.value = name === null;
  return name;
}
async function createFamily() {
  const name = checked(familyName.value);
  if (name !== null && (await props.run(() => props.source.createFamily(name), t.family.created)))
    familyName.value = "";
}
async function addChild(familyId: string) {
  const name = checked(childName.value);
  if (
    name !== null &&
    (await props.run(() => props.source.addChild(familyId, name), t.children.added))
  )
    childName.value = "";
}
async function rename(id: string) {
  const name = checked(editName.value);
  if (
    name !== null &&
    (await props.run(() => props.source.renameChild(id, name), t.children.renamed))
  )
    editing.value = null;
}
</script>

<template>
  <section class="kd-card kd-cloud-sec" aria-labelledby="fam-title" data-testid="family">
    <h2 id="fam-title">{{ t.family.heading }}</h2>
    <p v-if="invalid" class="kd-cloud-msg kd-cloud-msg--warning" role="alert">
      {{ t.errors.invalid_name }}
    </p>
    <template v-if="!family">
      <p class="kd-cloud-muted">{{ t.family.none }}</p>
      <form class="kd-cloud-row" novalidate @submit.prevent="createFamily">
        <label>
          <span>{{ t.family.name }}</span>
          <input
            v-model="familyName"
            class="form-control"
            maxlength="60"
            data-testid="family-name"
          />
        </label>
        <button class="btn btn-primary" :disabled="busy" data-testid="family-create">
          {{ t.family.create }}
        </button>
      </form>
    </template>
    <template v-else>
      <p class="kd-cloud-strong" data-testid="family-current">{{ family.name }}</p>
      <h3>{{ t.children.heading }}</h3>
      <p v-if="family.children.length === 0" class="kd-cloud-muted">{{ t.children.none }}</p>
      <ul v-else class="kd-cloud-list">
        <li v-for="c in family.children" :key="c.id" data-testid="child">
          <form
            v-if="editing === c.id"
            class="kd-cloud-row"
            novalidate
            @submit.prevent="rename(c.id)"
          >
            <label>
              <span>{{ t.children.name }}</span>
              <input v-model="editName" class="form-control" maxlength="60" />
            </label>
            <button class="btn btn-primary" :disabled="busy">{{ t.children.save }}</button>
            <button type="button" class="btn btn-outline-secondary" @click="editing = null">
              {{ t.children.cancel }}
            </button>
          </form>
          <template v-else>
            <span class="kd-cloud-strong">{{ c.name }}</span>
            <button
              type="button"
              class="btn btn-sm btn-outline-secondary"
              @click="((editing = c.id), (editName = c.name))"
            >
              {{ t.children.rename }}
            </button>
          </template>
        </li>
      </ul>
      <form class="kd-cloud-row" novalidate @submit.prevent="addChild(family.id)">
        <label>
          <span>{{ t.children.name }}</span>
          <input v-model="childName" class="form-control" maxlength="60" data-testid="child-name" />
          <small>{{ t.children.hint }}</small>
        </label>
        <button class="btn btn-primary" :disabled="busy" data-testid="child-add">
          {{ t.children.add }}
        </button>
      </form>
    </template>
  </section>
</template>
