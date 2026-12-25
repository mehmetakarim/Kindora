import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { draftToRules, rulesKey, rulesToDraft, type PolicyDraft, type SaveState } from "./model";
import type { ParentSource, PolicyAdminStatus, PolicyPreview } from "./types";
import { sanitizePreview, sanitizeStatus } from "./validate";

export const PREVIEW_DEBOUNCE_MS = 400;
export const SAVE_POLL_MS = 1000;
/** Agent'ın isteği işlemesi beklenen en uzun süre; sonrası "doğrulanamadı". */
export const SAVE_WAIT_MS = 15_000;
export const REFRESH_MS = 30_000;

function errorCode(e: unknown): string {
  const text = typeof e === "string" ? e : e instanceof Error ? e.message : "";
  return /^[a-z0-9_]{1,48}$/.test(text) ? text : "unexpected_error";
}

/**
 * Panelin durumu. Tek doğruluk kaynağı agent'tır: yürürlükteki kurallar,
 * önizleme ve kaydetme sonucu oradan okunur. Kaydetme iyimser değildir —
 * agent "uygulandı" demeden ekranda uygulanmış gösterilmez.
 */
export function useParentPolicy(source: ParentSource) {
  const status = shallowRef<PolicyAdminStatus | null>(null);
  const loadError = ref<string | null>(null);
  const draft = ref<PolicyDraft | null>(null);
  /** Taslağın dayandığı sürüm ve kurallar. */
  const baseRevision = ref(0);
  const baseKey = ref("");

  const preview = shallowRef<PolicyPreview | null>(null);
  const previewError = ref<string | null>(null);
  const previewing = ref(false);
  /** Yürürlükteki kuralların bugünkü değerlendirmesi (genel bakış). */
  const current = shallowRef<PolicyPreview | null>(null);

  const saveState = ref<SaveState>("ready");
  const saveCode = ref<string | null>(null);

  // Nesne alanı: bileşen kaldırıldıktan sonra süren bekleyişler bunu okur.
  const life = { alive: true };
  const stopped = () => !life.alive;
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  let refreshTimer: ReturnType<typeof setInterval> | undefined;
  let previewSeq = 0;

  const rules = computed(() => (draft.value ? draftToRules(draft.value) : null));
  const dirty = computed(() => rules.value !== null && rulesKey(rules.value) !== baseKey.value);
  const busy = computed(() => saveState.value === "sending" || saveState.value === "waiting");
  const canWrite = computed(() => status.value?.write_gate === "DEV_ADMIN_FILE");
  const canSave = computed(
    () =>
      canWrite.value &&
      dirty.value &&
      !busy.value &&
      !previewing.value &&
      preview.value?.valid === true,
  );

  function adopt(s: PolicyAdminStatus) {
    status.value = s;
    baseRevision.value = s.base_revision;
    // Taslağın dönüşümden geçmiş hâli temel alınır: yalnız kullanıcının
    // değişikliği "kaydedilmemiş" sayılır.
    const d = rulesToDraft(s.rules);
    draft.value = d;
    baseKey.value = rulesKey(draftToRules(d));
  }

  async function fetchStatus(): Promise<PolicyAdminStatus | null> {
    try {
      const s = sanitizeStatus(await source.load());
      if (s === null) {
        loadError.value = "invalid_response";
        return null;
      }
      loadError.value = null;
      return s;
    } catch (e) {
      loadError.value = errorCode(e);
      return null;
    }
  }

  async function refreshCurrent() {
    const s = status.value;
    if (s === null) return;
    try {
      current.value = sanitizePreview(await source.preview(s.rules));
    } catch {
      current.value = null;
    }
  }

  /** Durumu yeniden okur. Kaydedilmemiş değişiklik varsa taslağa dokunmaz. */
  async function load() {
    const s = await fetchStatus();
    if (!life.alive) return;
    if (s === null) {
      // Doğrulanamayan veri gösterilmez.
      if (status.value === null) draft.value = null;
      return;
    }
    if (draft.value === null || (!dirty.value && !busy.value)) adopt(s);
    else status.value = s;
    await refreshCurrent();
  }

  async function runPreview() {
    const r = rules.value;
    if (r === null) return;
    const seq = ++previewSeq;
    previewing.value = true;
    try {
      const p = sanitizePreview(await source.preview(r));
      if (seq !== previewSeq || !life.alive) return;
      preview.value = p;
      previewError.value = p === null ? "invalid_response" : null;
    } catch (e) {
      if (seq !== previewSeq || !life.alive) return;
      preview.value = null;
      previewError.value = errorCode(e);
    } finally {
      if (seq === previewSeq) previewing.value = false;
    }
  }

  watch(
    rules,
    (r, old) => {
      if (r === null || (old && rulesKey(r) === rulesKey(old))) return;
      if (saveState.value !== "ready" && !busy.value) {
        saveState.value = "ready";
        saveCode.value = null;
      }
      previewing.value = true;
      clearTimeout(previewTimer);
      previewTimer = setTimeout(() => void runPreview(), PREVIEW_DEBOUNCE_MS);
    },
    { deep: true },
  );

  /** Kaydedilmemiş değişiklikleri atar; yürürlükteki kurallara döner. */
  function reset() {
    if (status.value && !busy.value) {
      adopt(status.value);
      saveState.value = "ready";
      saveCode.value = null;
    }
  }

  const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

  async function save() {
    const r = rules.value;
    if (!canSave.value || r === null) return;
    saveState.value = "sending";
    saveCode.value = null;
    let requestId: number;
    try {
      requestId = (await source.save(baseRevision.value, r)).request_id;
    } catch (e) {
      saveState.value = "failed";
      saveCode.value = errorCode(e);
      return;
    }
    saveState.value = "waiting";
    const deadline = Date.now() + SAVE_WAIT_MS;
    while (!stopped() && Date.now() < deadline) {
      await wait(SAVE_POLL_MS);
      const s = await fetchStatus();
      if (stopped()) return;
      const result =
        s?.last_request?.request_id === requestId
          ? s.last_request
          : s?.history.find((h) => h.request_id === requestId);
      if (s === null || result === undefined) continue;
      if (result.outcome === "APPLIED") {
        adopt(s);
        saveState.value = "applied";
        await refreshCurrent();
        void runPreview();
      } else {
        // Önceki kurallar yürürlükte. Çakışmada güncel sürüm temel alınır,
        // taslak korunur: ebeveyn farkı görüp yeniden kaydedebilir.
        status.value = s;
        if (result.outcome === "REJECTED_CONFLICT") {
          baseRevision.value = s.base_revision;
          baseKey.value = rulesKey(draftToRules(rulesToDraft(s.rules)));
        }
        saveState.value = "failed";
        saveCode.value = result.code ?? result.outcome.toLowerCase();
        await refreshCurrent();
      }
      return;
    }
    // Zaman aşımı başarı ya da başarısızlık değildir.
    if (!stopped()) saveState.value = "unverified";
  }

  onMounted(async () => {
    await load();
    if (!life.alive) return;
    void runPreview();
    refreshTimer = setInterval(() => {
      if (!busy.value) void load();
    }, REFRESH_MS);
  });
  onBeforeUnmount(() => {
    life.alive = false;
    clearTimeout(previewTimer);
    clearInterval(refreshTimer);
  });

  return {
    kind: source.kind,
    status,
    loadError,
    draft,
    rules,
    dirty,
    busy,
    canWrite,
    canSave,
    preview,
    previewError,
    previewing,
    current,
    saveState,
    saveCode,
    load,
    reset,
    save,
  };
}
