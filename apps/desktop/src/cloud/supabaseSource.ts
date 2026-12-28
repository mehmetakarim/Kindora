import { createClient, isAuthError } from "@supabase/supabase-js";
import {
  type Claimed,
  CloudError,
  type CloudSource,
  type Device,
  type Family,
  type RecoveryStatus,
} from "./types.ts";

const AUTH_CODES: Record<string, string> = {
  invalid_credentials: "invalid_credentials",
  email_not_confirmed: "email_not_confirmed",
  weak_password: "weak_password",
  same_password: "same_password",
  user_already_exists: "account_exists",
  otp_expired: "invalid_otp",
  validation_failed: "invalid_input",
  email_address_invalid: "invalid_input",
  over_request_rate_limit: "rate_limited",
  over_email_send_rate_limit: "rate_limited",
};

function authError(e: unknown): CloudError {
  if (!isAuthError(e)) return new CloudError("offline");
  if (e.name === "AuthRetryableFetchError") return new CloudError("offline");
  return new CloudError(AUTH_CODES[e.code ?? ""] ?? "unknown");
}

interface DbError {
  code: string;
}
function dbError(e: DbError, status: number): CloudError {
  if (status === 0) return new CloudError("offline");
  if (status === 401) return new CloudError("session_expired");
  return new CloudError(e.code === "42501" ? "not_authorized" : "unknown");
}

interface FamilyRow {
  id: string;
  name: string;
  children: { id: string; display_name: string }[];
  devices: {
    id: string;
    child_id: string;
    name: string;
    status: Device["status"];
    agent_version: string;
    paired_at: string;
    last_seen_at: string | null;
  }[];
  device_pairing_requests: {
    id: string;
    device_name: string;
    check_number: string;
    expires_at: string;
    status: string;
    locally_approved_at: string | null;
  }[];
}

interface RecoveryRows {
  mine: { id: string; status: RecoveryStatus; check_number: string; created_at: string }[];
  notices: { id: string; device_id: string; created_at: string; objected: boolean }[];
}

/**
 * Gerçek sunucu (gerçek yerel Supabase'e karşı: supabase/tests/e2e/desktop.test.ts). Oturum YALNIZ bellekte tutulur (`persistSession: false`):
 * çocuk aynı Windows hesabını kullanabilir (ADR-0012), diske yazılan bir
 * yenileme belirteci ebeveyn yetkisi demek olurdu. Uygulama kapanınca oturum biter.
 */
export function createSupabaseSource(url: string, publishableKey: string): CloudSource {
  const client = createClient(url, publishableKey, {
    auth: { persistSession: false, autoRefreshToken: true, detectSessionInUrl: false },
  });
  const listeners = new Set<(email: string | null) => void>();
  let email: string | null = null;
  // Parola sıfırlama kodu oturum açar; yeni parola belirlenene kadar arayüz
  // oturum açılmış sayılmaz.
  let recovering = false;
  const publish = () => {
    for (const cb of listeners) cb(recovering ? null : email);
  };
  client.auth.onAuthStateChange((_event, session) => {
    email = session?.user.email ?? null;
    publish();
  });

  async function auth<T extends { error: unknown }>(op: Promise<T>): Promise<T> {
    let r: T;
    try {
      r = await op;
    } catch (e) {
      throw authError(e);
    }
    if (r.error) throw authError(r.error);
    return r;
  }

  async function rpc(
    name: string,
    args: Record<string, unknown>,
  ): Promise<Record<string, unknown>> {
    const r = await client.rpc(name, args);
    if (r.error) throw dbError(r.error, r.status);
    const body = r.data as { ok?: boolean; error?: string } | null;
    if (body?.ok !== true) throw new CloudError(body?.error ?? "unknown");
    return body;
  }
  const command = async (name: string, args: Record<string, unknown>) => {
    await rpc(name, args);
  };
  /** Bir kez dönen anahtar; gelmediyse işlem başarılı sayılmaz. */
  function secret(body: Record<string, unknown>, name: string): string {
    const v = body[name];
    if (typeof v !== "string" || v === "") throw new CloudError("unknown");
    return v;
  }
  async function claim(name: string, args: Record<string, unknown>): Promise<Claimed> {
    const body = await rpc(name, args);
    return { requestId: secret(body, "request_id"), approvalKey: secret(body, "approval_key") };
  }

  return {
    kind: "live",
    onSession(cb) {
      listeners.add(cb);
      cb(recovering ? null : email);
      return () => listeners.delete(cb);
    },
    async signUp(address, password, displayName) {
      try {
        await auth(
          client.auth.signUp({
            email: address,
            password,
            options: { data: { display_name: displayName } },
          }),
        );
      } catch (e) {
        // Sunucu ayarı bunu zaten gizler; ayar eksikse de arayüz hesabın var
        // olduğunu açıklamaz.
        if (!(e instanceof CloudError && e.code === "account_exists")) throw e;
      }
    },
    async confirmSignUp(address, token) {
      await auth(client.auth.verifyOtp({ email: address, token, type: "signup" }));
    },
    async resendSignUp(address) {
      await auth(client.auth.resend({ email: address, type: "signup" }));
    },
    async signIn(address, password) {
      await auth(client.auth.signInWithPassword({ email: address, password }));
    },
    async requestReset(address) {
      await auth(client.auth.resetPasswordForEmail(address));
    },
    async completeReset(address, token, password) {
      if (!recovering) {
        recovering = true;
        try {
          await auth(client.auth.verifyOtp({ email: address, token, type: "recovery" }));
        } catch (e) {
          recovering = false;
          throw e;
        }
      }
      // Parola reddedilirse kod tükenmiştir ama kurtarma oturumu sürer: yalnız
      // bu adım yinelenir.
      await auth(client.auth.updateUser({ password }));
      // Diğer oturumları kapatmak en iyi çabadır: parola zaten değişti.
      await client.auth.signOut({ scope: "others" }).catch(() => undefined);
      recovering = false;
      publish();
    },
    async abandonReset() {
      if (!recovering) return;
      await client.auth.signOut({ scope: "local" }).catch(() => undefined);
      recovering = false;
      publish();
    },
    async signOut() {
      // Ağ yoksa da yerel oturum silinir.
      await client.auth.signOut({ scope: "local" }).catch(() => undefined);
      email = null;
      publish();
    },
    async families() {
      const r = await client
        .from("families")
        .select(
          "id,name,children(id,display_name)," +
            "devices(id,child_id,name,status,agent_version,paired_at,last_seen_at)," +
            "device_pairing_requests(id,device_name,check_number,expires_at,status,locally_approved_at)",
        )
        .order("created_at");
      if (r.error) throw dbError(r.error, r.status);
      return (r.data as unknown as FamilyRow[]).map((f): Family => ({
        id: f.id,
        name: f.name,
        children: f.children.map((c) => ({ id: c.id, name: c.display_name })),
        devices: f.devices.map((d) => ({
          id: d.id,
          childId: d.child_id,
          name: d.name,
          status: d.status,
          agentVersion: d.agent_version,
          pairedAt: Date.parse(d.paired_at),
          lastSeenAt: d.last_seen_at === null ? null : Date.parse(d.last_seen_at),
        })),
        pending: f.device_pairing_requests
          .filter((p) => p.status === "claimed" && Date.parse(p.expires_at) > Date.now())
          .map((p) => ({
            id: p.id,
            deviceName: p.device_name,
            checkNumber: p.check_number,
            expiresAt: Date.parse(p.expires_at),
            locallyApproved: p.locally_approved_at !== null,
          })),
      }));
    },
    createFamily: (name) => command("create_family", { p_name: name }),
    async addChild(familyId, name) {
      const r = await client.from("children").insert({ family_id: familyId, display_name: name });
      if (r.error) throw dbError(r.error, r.status);
    },
    async renameChild(childId, name) {
      const r = await client
        .from("children")
        .update({ display_name: name })
        .eq("id", childId)
        .select("id");
      if (r.error) throw dbError(r.error, r.status);
      if (r.data.length === 0) throw new CloudError("not_authorized");
    },
    claimCode: (familyId, code) =>
      claim("claim_pairing_code", { p_family_id: familyId, p_code: code }),
    async approvePairing(requestId, childId, deviceName) {
      const body = await rpc("approve_pairing", {
        p_request_id: requestId,
        p_child_id: childId,
        p_device_name: deviceName,
      });
      return secret(body, "recovery_key");
    },
    rejectPairing: (requestId) => command("reject_pairing", { p_request_id: requestId }),
    revokeDevice: (deviceId) => command("revoke_device", { p_device_id: deviceId }),
    rotateRecoveryKey: async (deviceId) =>
      secret(await rpc("rotate_recovery_key", { p_device_id: deviceId }), "recovery_key"),
    async recoveries() {
      const r = await client.rpc("recovery_overview");
      if (r.error) throw dbError(r.error, r.status);
      const rows = r.data as RecoveryRows;
      return {
        mine: rows.mine.map((m) => ({
          id: m.id,
          status: m.status,
          checkNumber: m.check_number,
          createdAt: Date.parse(m.created_at),
        })),
        notices: rows.notices.map((n) => ({
          id: n.id,
          deviceId: n.device_id,
          createdAt: Date.parse(n.created_at),
          objected: n.objected,
        })),
      };
    },
    claimRecovery: (code) => claim("claim_recovery_code", { p_code: code }),
    recoverWithKey: (requestId, recoveryKey) =>
      command("recover_with_key", { p_request_id: requestId, p_recovery_key: recoveryKey }),
    withdrawRecovery: (requestId) => command("withdraw_recovery", { p_request_id: requestId }),
    objectRecovery: (requestId) => command("object_recovery", { p_request_id: requestId }),
  };
}
