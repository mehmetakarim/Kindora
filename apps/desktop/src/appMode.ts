import { invoke, isTauri } from "@tauri-apps/api/core";

export type AppMode = "child" | "parent";

/**
 * Hangi arayüzün gösterileceği. Bu yalnız bir GÖRÜNÜM seçimidir, yetki değil:
 * ebeveyn komutlarını Rust tarafı kipine göre reddeder, kaydetme ise dosya
 * sistemi izniyle sınırlıdır.
 *
 * - Tauri: `get_app_mode` (süreç `--parent` ile başlatıldıysa "parent").
 * - Tarayıcı (demo): adres `?parent` içeriyorsa ebeveyn demo arayüzü.
 * - Her hata ve bilinmeyen değer: çocuk arayüzü.
 */
export async function resolveAppMode(
  inTauri: boolean = isTauri(),
  search: string = window.location.search,
): Promise<AppMode> {
  if (!inTauri) return new URLSearchParams(search).has("parent") ? "parent" : "child";
  try {
    const mode: unknown = await invoke("get_app_mode");
    return mode === "parent" ? "parent" : "child";
  } catch {
    return "child";
  }
}
