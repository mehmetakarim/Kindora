import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { connectionStatus } from "../agent/presentation";
import type { AgentSource, AgentView } from "../agent/types";
import { sanitizeView } from "../agent/validate";

/** Kaynaktan beklenmeyen biçimde veri geldiğinde gösterilen metin. */
export const INVALID_DATA_MESSAGE =
  "Kindora'dan beklenmeyen bir yanıt geldi; doğrulanamayan bilgi gösterilmiyor.";

/** Agent durumunu kaynaktan okur, olaylara abone olur ve "şimdi"yi saniyede bir günceller. */
export function useAgent(source: AgentSource) {
  const view = shallowRef<AgentView | null>(null);
  const now = ref(Date.now());
  const refreshing = ref(false);
  const error = ref<string | null>(null);
  let unsubscribe: (() => void) | null = null;
  let timer: ReturnType<typeof setInterval> | null = null;

  // Her yük doğrulanır. Doğrulanamayan yük gösterilmez ve önceki değer de
  // ekranda bırakılmaz (eski veri güncelmiş gibi görünmesin).
  function accept(raw: unknown) {
    const v = sanitizeView(raw);
    view.value = v;
    error.value = v === null ? INVALID_DATA_MESSAGE : null;
  }

  onMounted(async () => {
    timer = setInterval(() => {
      now.value = Date.now();
    }, 1000);
    try {
      unsubscribe = await source.subscribe(accept);
      if (view.value === null && error.value === null) accept(await source.initial());
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    }
  });

  onBeforeUnmount(() => {
    if (timer !== null) clearInterval(timer);
    unsubscribe?.();
  });

  async function refresh() {
    if (refreshing.value) return;
    refreshing.value = true;
    error.value = null;
    try {
      await source.refresh();
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    } finally {
      // Rust tarafı da 1 sn'de birden sık iletmez; düğme kısa süre kilitli kalır.
      setTimeout(() => {
        refreshing.value = false;
      }, 1000);
    }
  }

  const status = computed(() => (view.value ? connectionStatus(view.value) : null));

  return { view, now, refreshing, error, status, refresh, kind: source.kind };
}
