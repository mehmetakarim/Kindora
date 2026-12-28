import { invoke, isTauri } from "@tauri-apps/api/core";
import type { PairingSource, PairingStatus } from "./types";

function createDemo(): PairingSource {
  let s: PairingStatus = { phase: "UNPAIRED" };
  const set = (next: PairingStatus) => Promise.resolve((s = next));
  return {
    kind: "demo",
    status: () => Promise.resolve(s),
    start: () =>
      set({
        phase: "PENDING",
        code: "DEMA2345",
        check_number: "042517",
        expires_in_secs: 600,
        device_name: "Örnek bilgisayar",
      }),
    cancel: () => set({ phase: "UNPAIRED", last_result: "cancelled" }),
    startRecovery: () => set({ ...s, recovery: { phase: "PENDING", code: "DEMA6789" } }),
    approve: () => Promise.resolve(),
  };
}

export function createPairingSource(inTauri: boolean = isTauri()): PairingSource {
  if (!inTauri) return createDemo();
  return {
    kind: "tauri",
    status: () => invoke<PairingStatus>("pairing_status"),
    start: () => invoke<PairingStatus>("pairing_start"),
    cancel: () => invoke<PairingStatus>("pairing_cancel"),
    startRecovery: () => invoke<PairingStatus>("recovery_start"),
    approve: (subject, checkNumber, approvalKey) =>
      invoke("parent_approve_ownership", { subject, checkNumber, approvalKey }),
  };
}
