// Cihaz isteği imzası (ADR-0019 §4). Rust eşi: crates/device-cloud/src/protocol.rs
// — imzalanan metin iki tarafta AYNI olmalıdır (ortak sınama değeri testlerde).

export const SIGNATURE_VERSION = "KINDORA-DEVICE-V1";
/** Sunucu saatinden kabul edilen en büyük sapma. */
export const MAX_SKEW_MS = 5 * 60 * 1000;
export const MAX_BODY_BYTES = 2048;

export const ACTIONS = [
  "pairing-start",
  "pairing-status",
  "pairing-cancel",
  "sync",
  "local-approval",
  "recovery-start",
  "recovery-status",
] as const;
export type Action = (typeof ACTIONS)[number];

export function b64url(bytes: Uint8Array): string {
  return btoa(String.fromCharCode(...bytes)).replaceAll("+", "-").replaceAll("/", "_")
    .replaceAll("=", "");
}

export function fromB64url(text: string, length: number): Uint8Array<ArrayBuffer> | null {
  if (!/^[A-Za-z0-9_-]+$/.test(text)) return null;
  try {
    const raw = Uint8Array.from(
      atob(text.replaceAll("-", "+").replaceAll("_", "/")),
      (c) => c.charCodeAt(0),
    );
    // Kanonik olmayan yazım (artık bitler) kabul edilmez.
    return raw.length === length && b64url(raw) === text ? raw : null;
  } catch {
    return null;
  }
}

export async function sha256(bytes: Uint8Array<ArrayBuffer>): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
}

export async function thumbprint(publicKey: Uint8Array<ArrayBuffer>): Promise<string> {
  return b64url(await sha256(publicKey));
}

/** Çocuk ve ebeveyn ekranında karşılaştırılan 6 haneli denetim sayısı. */
export async function checkNumber(publicKey: Uint8Array<ArrayBuffer>): Promise<string> {
  const h = await sha256(publicKey);
  const n = ((h[0] << 24) | (h[1] << 16) | (h[2] << 8) | h[3]) >>> 0;
  return String(n % 1_000_000).padStart(6, "0");
}

export async function signingText(
  action: Action,
  key: string,
  timestamp: string,
  nonce: string,
  body: Uint8Array<ArrayBuffer>,
): Promise<string> {
  return [SIGNATURE_VERSION, action, key, timestamp, nonce, b64url(await sha256(body))].join("\n");
}

export interface SignedHeaders {
  key: string;
  timestamp: string;
  nonce: string;
  signature: Uint8Array<ArrayBuffer>;
}

export function readHeaders(h: Headers): SignedHeaders | null {
  const key = h.get("x-kindora-key") ?? "";
  const timestamp = h.get("x-kindora-timestamp") ?? "";
  const nonce = h.get("x-kindora-nonce") ?? "";
  const signature = fromB64url(h.get("x-kindora-signature") ?? "", 64);
  if (
    !fromB64url(key, 32) || !fromB64url(nonce, 16) || !/^[0-9]{13}$/.test(timestamp) || !signature
  ) return null;
  return { key, timestamp, nonce, signature };
}

export async function verify(
  publicKey: Uint8Array<ArrayBuffer>,
  headers: SignedHeaders,
  action: Action,
  body: Uint8Array<ArrayBuffer>,
): Promise<boolean> {
  try {
    const key = await crypto.subtle.importKey(
      "raw",
      publicKey,
      { name: "ECDSA", namedCurve: "P-256" },
      false,
      ["verify"],
    );
    const text = await signingText(action, headers.key, headers.timestamp, headers.nonce, body);
    return await crypto.subtle.verify(
      { name: "ECDSA", hash: "SHA-256" },
      key,
      headers.signature,
      new TextEncoder().encode(text),
    );
  } catch {
    return false; // eğri üzerinde olmayan nokta vb.
  }
}
