import { isTauri } from "@tauri-apps/api/core";
import { createDemoParentSource } from "./demoSource";
import { createTauriParentSource } from "./tauriSource";
import type { ParentSource } from "./types";

/** Tauri içinde her zaman gerçek kaynak; demo yalnız tarayıcıda. */
export function createParentSource(inTauri: boolean = isTauri()): ParentSource {
  return inTauri ? createTauriParentSource() : createDemoParentSource();
}
