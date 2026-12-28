import { computed, onScopeDispose, ref, shallowRef } from "vue";
import { trCloud } from "../i18n/trCloud";
import { CloudError, type CloudSource, type Family, type Recoveries } from "./types";

/** Çocuk aynı bilgisayardaysa açık kalan panel yetki olmamalı. */
export const IDLE_SIGN_OUT_MS = 15 * 60_000;
const REFRESH_MS = 15_000;

export function errorCode(e: unknown): string {
  return e instanceof CloudError ? e.code : "unknown";
}

export function useCloud(source: CloudSource) {
  const email = ref<string | null>(null);
  const families = shallowRef<Family[] | null>(null);
  const recoveries = shallowRef<Recoveries>({ mine: [], notices: [] });
  const selectedId = ref<string | null>(null);
  const busy = ref(false);
  /** Son işlemin sonucu. `tone` yalnız sunucu yanıtı geldiyse "success" olur. */
  const message = shallowRef<{ tone: "success" | "warning"; text: string } | null>(null);
  const loadError = ref<string | null>(null);
  const now = ref(Date.now());

  const family = computed(
    () => families.value?.find((f) => f.id === selectedId.value) ?? families.value?.[0] ?? null,
  );

  // Oturum değiştikten sonra gelen eski yanıt yeni kullanıcıya gösterilmez.
  let epoch = 0;
  async function load(): Promise<void> {
    const mine = epoch;
    try {
      const [data, open] = await Promise.all([source.families(), source.recoveries()]);
      if (mine !== epoch) return;
      families.value = data;
      recoveries.value = open;
      loadError.value = null;
    } catch (e) {
      if (mine !== epoch) return;
      loadError.value = errorCode(e);
      if (loadError.value === "session_expired") await source.signOut();
    }
    now.value = Date.now();
  }

  let idleSince = Date.now();
  const active = () => {
    idleSince = Date.now();
  };
  const events = ["pointerdown", "keydown"] as const;
  for (const e of events) window.addEventListener(e, active, { passive: true });

  const off = source.onSession((address) => {
    if (address === email.value) return;
    email.value = address;
    epoch++;
    families.value = null;
    recoveries.value = { mine: [], notices: [] };
    selectedId.value = null;
    loadError.value = null;
    idleSince = Date.now();
    if (address !== null) {
      message.value = null;
      void load();
    }
  });

  const timer = setInterval(() => {
    now.value = Date.now();
    if (email.value === null) return;
    if (now.value - idleSince >= IDLE_SIGN_OUT_MS) {
      void source.signOut();
      message.value = { tone: "warning", text: trCloud.idleSignOut };
      return;
    }
    if (!busy.value) void load();
  }, REFRESH_MS);

  onScopeDispose(() => {
    epoch++;
    clearInterval(timer);
    off();
    for (const e of events) window.removeEventListener(e, active);
  });

  /** Bir işlemi yürütür ve listeyi sunucudan yeniler. Başarılıysa true. */
  async function run(op: () => Promise<void>, done: string): Promise<boolean> {
    if (busy.value) return false;
    busy.value = true;
    message.value = null;
    try {
      await op();
      message.value = { tone: "success", text: done };
      return true;
    } catch (e) {
      const code = errorCode(e);
      // Yanıt gelmediyse işlem sunucuda gerçekleşmiş olabilir.
      message.value = {
        tone: "warning",
        text: code === "offline" ? trCloud.unverified : errorText(code),
      };
      return false;
    } finally {
      await load();
      busy.value = false;
    }
  }

  return {
    email,
    families,
    family,
    recoveries,
    selectedId,
    busy,
    message,
    loadError,
    now,
    load,
    run,
  };
}

export function errorText(code: string): string {
  const texts: Record<string, string> = trCloud.errors;
  return texts[code] ?? trCloud.errors.unknown;
}
