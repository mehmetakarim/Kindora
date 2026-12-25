// P2.A — `ipc_protocol::policy_admin` ile birebir (ADR-0018). Panel kuralları
// yalnız düzenler; doğrulama, değerlendirme ve uygulama agent'tadır.

import type { PolicyEvaluation, PolicySource, PolicyStatus } from "../agent/types";

/** `HH:MM` çifti; bitiş için `24:00` geçerlidir. */
export type HourRange = [string, string];

export interface DayRules {
  limit_secs?: number;
  allowed_hours?: HourRange[];
}

export interface PolicyRules {
  daily_limit_secs: number;
  weekday_limit_secs?: number;
  weekend_limit_secs?: number;
  allowed_hours?: { weekday?: HourRange[]; weekend?: HourRange[] };
  /** Gün adları: `mon` … `sun`. */
  schedule?: Record<string, DayRules>;
  break_interval_secs: number;
  break_duration_secs: number;
  first_warning_secs: number;
  final_warning_secs: number;
  idle_threshold_secs: number;
}

export type WriteGate = "DISABLED" | "DEV_ADMIN_FILE" | "UNAVAILABLE";
export type ChangeOutcome =
  "APPLIED" | "REJECTED_INVALID" | "REJECTED_CONFLICT" | "REJECTED_UNTRUSTED" | "FAILED_STORE";

export interface PolicyChange {
  at_ms: number;
  request_id: number;
  outcome: ChangeOutcome;
  code?: string;
  from_revision: number;
  to_revision: number;
  authority: string;
}

export interface ManagedPolicyMeta {
  schema_version: number;
  policy_id: string;
  revision: number;
  device_id?: string;
  child_id?: string;
  updated_at_ms: number;
  updated_by: string;
}

export interface PolicyAdminStatus {
  snapshot_version: number;
  write_gate: WriteGate;
  gate_detail?: string;
  source: PolicySource | "PARENT_LOCAL";
  policy_status: PolicyStatus;
  base_revision: number;
  managed?: ManagedPolicyMeta;
  rules: PolicyRules;
  last_request?: PolicyChange;
  history: PolicyChange[];
  computed_at_ms: number;
}

export interface DayPreview {
  limit_secs: number;
  windows?: [number, number][];
}

export interface PolicyPreview {
  valid: boolean;
  error?: string;
  error_detail?: string;
  evaluation?: PolicyEvaluation;
  week?: DayPreview[];
  next_break_in_secs?: number;
  computed_at_ms: number;
  /** Yalnız demo kaynağı: değerler sabit bir örnektir, hesap değildir. */
  demo?: boolean;
}

export interface SaveReceipt {
  request_id: number;
}

/**
 * Veri kaynağı. `save` yalnız isteği **iletir**; uygulanıp uygulanmadığı
 * `load` ile agent'tan okunur. Hata durumunda kısa bir kod fırlatılır.
 */
export interface ParentSource {
  readonly kind: "tauri" | "demo";
  load(): Promise<PolicyAdminStatus>;
  preview(rules: PolicyRules): Promise<PolicyPreview>;
  save(baseRevision: number, rules: PolicyRules): Promise<SaveReceipt>;
}
