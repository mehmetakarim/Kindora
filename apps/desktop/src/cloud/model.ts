import type { Device } from "./types";

const ALPHABET = /^[2-9A-HJ-NP-Z]{8}$/;

/** Elle yazılan kod ya da QR metni → 8 karakterlik kod; tanınmazsa null. */
export function parsePairingCode(input: string): string | null {
  const text = input.trim();
  let raw = text;
  if (/^kindora:/i.test(text)) {
    const q = /^kindora:\/\/pair\?(.*)$/i.exec(text)?.[1];
    if (q === undefined) return null;
    const params = new URLSearchParams(q);
    if (params.get("v") !== "1") return null;
    raw = params.get("code") ?? "";
  }
  const code = raw.replace(/[\s-]/g, "").toUpperCase();
  return ALPHABET.test(code) ? code : null;
}

export function formatCode(code: string): string {
  return `${code.slice(0, 4)}-${code.slice(4)}`;
}

/** Uzun anahtarlar dörderli gruplarla gösterilir. */
export function formatKey(key: string): string {
  return key.match(/.{1,4}/g)?.join("-") ?? key;
}

/** Elle yazılan onay (16) ya da kurtarma (20) anahtarı; biçimi uymazsa null. */
export function parseKey(input: string, length: 16 | 20): string | null {
  const key = input.replace(/[\s-]/g, "").toUpperCase();
  return key.length === length && /^[2-9A-HJ-NP-Z]+$/.test(key) ? key : null;
}

/** Sunucudaki kısıtla aynı: 1–60 karakter, denetim karakteri yok. */
export function cleanName(input: string): string | null {
  const name = input.trim();
  const length = Array.from(name).length; // sunucu gibi kod noktası sayar
  return length >= 1 && length <= 60 && !/\p{Cc}/u.test(name) ? name : null;
}

export function passwordOk(p: string): boolean {
  return p.length >= 10 && /[A-Za-z]/.test(p) && /\d/.test(p);
}

/** Cihaz 5 dakikada bir eşitler; iki kaçırma bağlantı kopması sayılmaz. */
export const CONNECTED_WINDOW_MS = 12 * 60_000;

export type Connection = "revoked" | "never" | "connected" | "offline";

export function connection(d: Device, now: number): Connection {
  if (d.status === "revoked") return "revoked";
  if (d.lastSeenAt === null) return "never";
  return now - d.lastSeenAt <= CONNECTED_WINDOW_MS ? "connected" : "offline";
}
