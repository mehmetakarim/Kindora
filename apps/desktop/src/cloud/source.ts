import { isTauri } from "@tauri-apps/api/core";
import { createDemoCloudSource } from "./demoSource";
import type { CloudSource } from "./types";

export type CloudSetup =
  | { state: "ready"; source: CloudSource }
  | { state: "unconfigured" }
  | { state: "misconfigured"; code: string };

/** Gizli anahtar istemciye konmuşsa çalışmayı reddeder. */
export function isSecretKey(key: string): boolean {
  if (key.startsWith("sb_secret_")) return true;
  const payload = key.split(".")[1];
  if (!key.startsWith("eyJ") || payload === undefined) return false;
  try {
    const role = (
      JSON.parse(atob(payload.replaceAll("-", "+").replaceAll("_", "/"))) as { role?: unknown }
    ).role;
    return role !== "anon";
  } catch {
    return true;
  }
}

export function checkConfig(url: string, key: string): string | null {
  if (isSecretKey(key)) return "secret_key_in_client";
  // Yerel geliştirme dışında yalnız HTTPS.
  if (!/^https:\/\/[a-z0-9.-]+$/i.test(url) && !/^http:\/\/127\.0\.0\.1:\d+$/.test(url)) {
    return "insecure_url";
  }
  return null;
}

/**
 * Ayar varsa gerçek sunucu. Ayar yoksa: Tauri'de bulut hesabı kapalıdır (örnek
 * veri GÖSTERİLMEZ), tarayıcıda açıkça işaretli demo kullanılır.
 */
export async function createCloudSetup(
  env: { url?: string; key?: string } = {
    url: import.meta.env.VITE_SUPABASE_URL,
    key: import.meta.env.VITE_SUPABASE_PUBLISHABLE_KEY,
  },
  inTauri: boolean = isTauri(),
): Promise<CloudSetup> {
  if (!env.url || !env.key) {
    return inTauri
      ? { state: "unconfigured" }
      : { state: "ready", source: createDemoCloudSource() };
  }
  const code = checkConfig(env.url, env.key);
  if (code !== null) return { state: "misconfigured", code };
  // Çocuk arayüzü bu kütüphaneyi hiç yüklemez.
  const { createSupabaseSource } = await import("./supabaseSource");
  return { state: "ready", source: createSupabaseSource(env.url, env.key) };
}
