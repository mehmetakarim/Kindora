// Yerel Supabase'e karşı uçtan uca test yardımcıları. Yalnız sentetik
// `example.test` adresleri kullanılır; e-postalar yerel posta kutusundan okunur.
import { execFileSync } from "node:child_process";
import { createHash, randomBytes, webcrypto } from "node:crypto";
import { createClient, type SupabaseClient } from "@supabase/supabase-js";

const supabaseDir = new URL("../..", import.meta.url).pathname;

function localStack(): { url: string; key: string; mail: string } {
  const out = execFileSync(
    decodeURIComponent(`${supabaseDir}node_modules/.bin/supabase`),
    ["status", "-o", "json", "--workdir", decodeURIComponent(`${supabaseDir}..`)],
    { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] },
  );
  const s = JSON.parse(out.slice(out.indexOf("{"))) as Record<string, string>;
  const url = s.API_URL ?? "";
  // Bu testler hesap açar ve veri yazar: yalnız yerel ortama karşı çalışır.
  if (!/^http:\/\/(127\.0\.0\.1|localhost):\d+$/.test(url)) throw new Error("yerel ortam değil");
  return {
    url,
    key: s.PUBLISHABLE_KEY ?? s.ANON_KEY ?? "",
    mail: s.MAILPIT_URL ?? s.INBUCKET_URL ?? "http://127.0.0.1:54324",
  };
}
export const stack = localStack();

export const run = randomBytes(4).toString("hex");
export const PASSWORD = `Test-${randomBytes(9).toString("hex")}`;
export const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export function newClient(): SupabaseClient {
  return createClient(stack.url, stack.key, {
    auth: { persistSession: false, autoRefreshToken: false, detectSessionInUrl: false },
  });
}

/** Adrese gelen `nth`. (1'den) e-postadaki 6 haneli kod. */
export async function mailCode(address: string, nth = 1): Promise<string> {
  for (let i = 0; i < 50; i++) {
    const q = encodeURIComponent(`to:"${address}"`);
    const r = await fetch(`${stack.mail}/api/v1/search?query=${q}`);
    const { messages } = (await r.json()) as { messages: { ID: string }[] };
    if (messages.length >= nth) {
      // Liste en yeniden eskiye sıralıdır.
      const id = messages[messages.length - nth]?.ID ?? "";
      const m = (await (await fetch(`${stack.mail}/api/v1/message/${id}`)).json()) as { HTML: string };
      const code = /<strong>(\d{6})<\/strong>/.exec(m.HTML)?.[1];
      if (!code) throw new Error(`e-postada kod yok: ${m.HTML.replace(/\d/g, "#").slice(0, 300)}`);
      return code;
    }
    await sleep(200);
  }
  throw new Error("e-posta gelmedi");
}

export async function newParent(name: string) {
  const email = `${name}-${run}@example.test`;
  const client = newClient();
  const up = await client.auth.signUp({ email, password: PASSWORD });
  if (up.error) throw up.error;
  const v = await client.auth.verifyOtp({ email, token: await mailCode(email), type: "signup" });
  if (v.error) throw v.error;
  return { email, client };
}

export async function call(c: SupabaseClient, fn: string, args: Record<string, unknown>) {
  const { data, error } = await c.rpc(fn, args);
  if (error) throw new Error(`${fn}: ${error.code} ${error.message}`);
  return data as Record<string, unknown> & { ok: boolean; error?: string };
}

export async function newFamily(c: SupabaseClient, name: string) {
  const f = await call(c, "create_family", { p_name: name });
  const child = await c
    .from("children")
    .insert({ family_id: f.family_id, display_name: `Çocuk ${name}` })
    .select("id")
    .single();
  if (child.error) throw child.error;
  return { family: f.family_id as string, child: child.data.id as string };
}

const b64 = (b: Uint8Array | ArrayBuffer) => Buffer.from(b as Uint8Array).toString("base64url");
const sha = (b: string | Uint8Array) => createHash("sha256").update(b).digest();

/** Windows agent'ının protokol eşi (crates/device-cloud). */
export class FakeDevice {
  private readonly keys: webcrypto.CryptoKeyPair;
  readonly publicKey: string;
  readonly thumb: string;
  // Node'un tür silme kipi kurucu parametresinde alan tanımını desteklemez.
  private constructor(keys: webcrypto.CryptoKeyPair, publicKey: string, thumb: string) {
    this.keys = keys;
    this.publicKey = publicKey;
    this.thumb = thumb;
  }
  static async create(): Promise<FakeDevice> {
    const keys = await webcrypto.subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, false, [
      "sign",
      "verify",
    ]);
    const raw = new Uint8Array(await webcrypto.subtle.exportKey("raw", keys.publicKey));
    return new FakeDevice(keys, b64(raw), b64(sha(raw)));
  }
  async sign(action: string, body: string, opts: { at?: number; nonce?: string } = {}) {
    const at = String(opts.at ?? Date.now());
    const nonce = opts.nonce ?? b64(randomBytes(16));
    const text = ["KINDORA-DEVICE-V1", action, this.thumb, at, nonce, b64(sha(body))].join("\n");
    const sig = await webcrypto.subtle.sign(
      { name: "ECDSA", hash: "SHA-256" },
      this.keys.privateKey,
      new TextEncoder().encode(text),
    );
    return {
      "x-kindora-key": this.thumb,
      "x-kindora-timestamp": at,
      "x-kindora-nonce": nonce,
      "x-kindora-signature": b64(sig),
    };
  }
  async send(action: string, body: object, headers?: Record<string, string>) {
    const text = JSON.stringify(body);
    return await post(action, text, headers ?? (await this.sign(action, text)));
  }
  /** Cihazda yönetici izniyle girilen onay anahtarı. */
  approve(key: unknown, subject = "pairing", kind = "dev") {
    return this.send("local-approval", { subject, approval_key: key, account_kind: kind });
  }
  start() {
    return this.send("pairing-start", {
      public_key: this.publicKey,
      device_name: "Test PC",
      platform: "dev",
      agent_version: "0.1.0",
    });
  }
}

export async function post(action: string, body: string, headers: Record<string, string>) {
  const r = await fetch(`${stack.url}/functions/v1/device/${action}`, {
    method: "POST",
    headers: { "content-type": "application/json", ...headers },
    body,
  });
  return { status: r.status, body: (await r.json()) as Record<string, unknown> };
}
