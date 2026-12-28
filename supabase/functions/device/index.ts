// Kindora cihaz ucu (ADR-0019). Cihazın Supabase oturumu yoktur: her istek
// cihazın özel anahtarıyla imzalıdır. Bu işlev imzayı doğrular, sonra durum
// değişikliğini tek bir veritabanı işlevine bırakır.
//
// Kayda istek gövdesi, eşleştirme kodu, imza veya anahtar YAZILMAZ.

import {
  type Action,
  ACTIONS,
  b64url,
  checkNumber,
  fromB64url,
  MAX_BODY_BYTES,
  MAX_SKEW_MS,
  readHeaders,
  sha256,
  thumbprint,
  verify,
} from "./verify.ts";

const URL_BASE = Deno.env.get("SUPABASE_URL") ?? "";

function serverKey(): string {
  // Yeni projeler `SUPABASE_SECRET_KEYS` (JSON) verir; eskileri service_role.
  try {
    const keys: Record<string, string> = JSON.parse(Deno.env.get("SUPABASE_SECRET_KEYS") ?? "{}");
    if (typeof keys.default === "string") return keys.default;
  } catch { /* biçim bilinmiyor: eski anahtara düş */ }
  return Deno.env.get("SUPABASE_SERVICE_ROLE_KEY") ?? "";
}
const SERVER_KEY = serverKey();

type Json = Record<string, unknown>;

const STATUS: Record<string, number> = {
  replayed: 409,
  rate_limited: 429,
  key_reused: 409,
  unknown_pairing: 404,
  pairing_closed: 409,
  unknown_device: 401,
  device_revoked: 403,
  wrong_approval: 403,
  account_not_supported: 403,
  recovery_open: 409,
  recovery_closed: 409,
  unknown_recovery: 404,
};

function reply(status: number, body: Json): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
}
const deny = (status: number, error: string, extra: Json = {}) =>
  reply(status, { ok: false, error, ...extra });

async function rpc(name: string, args: Json): Promise<unknown> {
  const headers: Record<string, string> = {
    apikey: SERVER_KEY,
    "content-type": "application/json",
  };
  if (SERVER_KEY.startsWith("eyJ")) headers.authorization = `Bearer ${SERVER_KEY}`;
  const r = await fetch(`${URL_BASE}/rest/v1/rpc/${name}`, {
    method: "POST",
    headers,
    body: JSON.stringify(args),
  });
  if (!r.ok) {
    // Veritabanı ayrıntısı istemciye ve kayda taşınmaz; yalnız işlev adı ve durum.
    await r.body?.cancel();
    console.error(`rpc_failed name=${name} status=${r.status}`);
    throw new Error("rpc_failed");
  }
  return await r.json();
}

function text(v: unknown, max: number): string | null {
  return typeof v === "string" && v.length >= 1 && v.length <= max && v === v.trim() &&
      // deno-lint-ignore no-control-regex
      !/[\u0000-\u001f\u007f-\u009f]/.test(v)
    ? v
    : null;
}

/** Fazla alan reddedilir: istemci beklenmeyen bir bilgi göndermiş olamaz. */
function hasOnly(body: Json, keys: string[]): boolean {
  return Object.keys(body).every((k) => keys.includes(k));
}

async function readBody(req: Request): Promise<Uint8Array<ArrayBuffer> | null> {
  if (Number(req.headers.get("content-length") ?? "0") > MAX_BODY_BYTES) return null;
  const parts: Uint8Array[] = [];
  let total = 0;
  for await (const chunk of req.body ?? []) {
    total += chunk.length;
    if (total > MAX_BODY_BYTES) return null;
    parts.push(chunk);
  }
  const out = new Uint8Array(total);
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

async function handle(req: Request): Promise<Response> {
  if (req.method !== "POST") return deny(405, "method_not_allowed");
  const action = new URL(req.url).pathname.split("/").pop() as Action;
  if (!ACTIONS.includes(action)) return deny(404, "unknown_action");

  const raw = await readBody(req);
  if (!raw) return deny(413, "body_too_large");
  const signed = readHeaders(req.headers);
  if (!signed) return deny(401, "invalid_signature");
  // Sunucu zamanı döner: saati yanlış cihaz yalnız imza zamanını düzeltir.
  const now = Date.now();
  if (Math.abs(now - Number(signed.timestamp)) > MAX_SKEW_MS) {
    return deny(401, "stale_timestamp", { server_time_ms: now });
  }
  let body: Json;
  try {
    const parsed: unknown = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(raw));
    if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) throw new Error();
    body = parsed as Json;
  } catch {
    return deny(400, "invalid_body");
  }

  // Anahtar: ilk istekte gövdeden (sahiplik imzayla kanıtlanır), sonrakilerde
  // YALNIZ sunucudaki kayıttan gelir.
  const publicText = action === "pairing-start"
    ? body.public_key
    : await rpc("device_api_key", { p_thumbprint: signed.key });
  const publicKey = typeof publicText === "string" ? fromB64url(publicText, 65) : null;
  if (
    !publicKey || (await thumbprint(publicKey)) !== signed.key ||
    !(await verify(publicKey, signed, action, raw))
  ) return deny(401, "invalid_signature");

  const base = { p_thumbprint: signed.key, p_nonce: signed.nonce };
  const uuid = (v: unknown) =>
    typeof v === "string" && /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/.test(v) ? v : null;
  const pairingId = uuid(body.pairing_id);
  const recoveryId = uuid(body.recovery_id);
  const version = text(body.agent_version, 32);
  let result: unknown;
  switch (action) {
    case "pairing-start": {
      const name = text(body.device_name, 60);
      const platform = body.platform === "windows" || body.platform === "dev"
        ? body.platform
        : null;
      if (
        !name || !platform || !version ||
        !hasOnly(body, ["public_key", "device_name", "platform", "agent_version"])
      ) return deny(400, "invalid_body");
      const ip = (req.headers.get("x-forwarded-for") ?? "").split(",")[0].trim() || "unknown";
      result = await rpc("device_api_pairing_start", {
        ...base,
        p_public_key: b64url(publicKey),
        p_check_number: await checkNumber(publicKey),
        p_device_name: name,
        p_platform: platform,
        p_agent_version: version,
        // Ağ adresinin kendisi saklanmaz.
        p_ip_hash: b64url(await sha256(new TextEncoder().encode(`kindora-ip:${ip}`))),
      });
      break;
    }
    case "pairing-status":
    case "pairing-cancel":
      if (!pairingId || !hasOnly(body, ["pairing_id"])) return deny(400, "invalid_body");
      result = await rpc(
        action === "pairing-status" ? "device_api_pairing_status" : "device_api_pairing_cancel",
        { ...base, p_pairing_id: pairingId },
      );
      break;
    case "sync":
      if (!version || !hasOnly(body, ["agent_version"])) return deny(400, "invalid_body");
      result = await rpc("device_api_sync", { ...base, p_agent_version: version });
      break;
    case "local-approval": {
      const key = text(body.approval_key, 32);
      const account = text(body.account_kind, 16);
      if (
        !key || !account || (body.subject !== "pairing" && body.subject !== "recovery") ||
        !hasOnly(body, ["subject", "approval_key", "account_kind"])
      ) return deny(400, "invalid_body");
      result = await rpc("device_api_local_approval", {
        ...base,
        p_subject: body.subject,
        p_approval_key: key,
        p_account_kind: account,
      });
      break;
    }
    case "recovery-start":
      if (!hasOnly(body, [])) return deny(400, "invalid_body");
      result = await rpc("device_api_recovery_start", {
        ...base,
        p_check_number: await checkNumber(publicKey),
      });
      break;
    case "recovery-status":
      if (!recoveryId || !hasOnly(body, ["recovery_id"])) return deny(400, "invalid_body");
      result = await rpc("device_api_recovery_status", { ...base, p_recovery_id: recoveryId });
      break;
  }
  const out = result as Json;
  return reply(out.ok === true ? 200 : STATUS[String(out.error)] ?? 400, out);
}

Deno.serve(async (req) => {
  try {
    return await handle(req);
  } catch {
    return deny(503, "unavailable");
  }
});
