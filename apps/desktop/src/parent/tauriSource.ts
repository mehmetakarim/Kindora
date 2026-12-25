import { invoke } from "@tauri-apps/api/core";
import type { ParentSource, PolicyAdminStatus, PolicyPreview, SaveReceipt } from "./types";

/**
 * Gerçek kaynak (src-tauri/src/parent.rs). Okuma ve önizleme salt okunurdur;
 * `save` kuralları agent klasöründeki istek dosyasına yazar — uygulayıp
 * uygulamamaya agent karar verir.
 */
export function createTauriParentSource(): ParentSource {
  return {
    kind: "tauri",
    load: () => invoke<PolicyAdminStatus>("parent_get_policy"),
    preview: (rules) => invoke<PolicyPreview>("parent_preview_policy", { rules }),
    save: (baseRevision, rules) =>
      invoke<SaveReceipt>("parent_save_policy", { baseRevision, rules }),
  };
}
