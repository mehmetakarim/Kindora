// crates/ipc-protocol/src/pairing.rs eşi. Anahtar, imza veya cihaz kimliği yoktur.
export type PairingPhase =
  "DISABLED" | "UNPAIRED" | "STARTING" | "PENDING" | "CLAIMED" | "PAIRED" | "UNAVAILABLE";

export interface RecoveryView {
  phase: "STARTING" | "PENDING" | "CLAIMED" | "REVIEWING";
  code?: string | null;
  expires_in_secs?: number | null;
  owner_hint?: string | null;
}

export interface PairingStatus {
  phase: PairingPhase;
  detail?: string | null;
  code?: string | null;
  check_number?: string | null;
  expires_in_secs?: number | null;
  device_name?: string | null;
  family_name?: string | null;
  child_name?: string | null;
  /** Yalnız CLAIMED: bağlanılacak hesabın maskelenmiş adresi. */
  owner_hint?: string | null;
  locally_approved?: boolean;
  recovery?: RecoveryView | null;
  recovery_result?: string | null;
  last_sync_ms?: number | null;
  last_result?: string | null;
  request_result?: string | null;
}

export interface PairingSource {
  readonly kind: "demo" | "tauri";
  status(): Promise<PairingStatus>;
  start(): Promise<PairingStatus>;
  cancel(): Promise<PairingStatus>;
  startRecovery(): Promise<PairingStatus>;
  /**
   * Cihazdaki sahiplik onayı (yalnız ebeveyn kipi, yönetici izni gerekir).
   * Hatayı düz metin kodla reddeder; başarı yalnız "yazıldı" demektir.
   */
  approve(subject: "pairing" | "recovery", checkNumber: string, approvalKey: string): Promise<void>;
}
