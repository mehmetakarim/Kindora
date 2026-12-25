import type {
  ParentSource,
  PolicyAdminStatus,
  PolicyChange,
  PolicyPreview,
  PolicyRules,
} from "./types";

/** İstenen örnek değerler: yalnız demo; gerçek politika olarak uygulanmaz. */
export const DEMO_RULES: PolicyRules = {
  daily_limit_secs: 7200,
  weekday_limit_secs: 7200,
  weekend_limit_secs: 10_800,
  allowed_hours: { weekday: [["16:00", "20:00"]], weekend: [["10:00", "21:00"]] },
  break_interval_secs: 2700,
  break_duration_secs: 600,
  first_warning_secs: 300,
  final_warning_secs: 60,
  idle_threshold_secs: 300,
};

/**
 * DEMO kaynağı — yalnız tarayıcıda (Tauri dışında) arayüz geliştirmek için.
 * Gerçek Agent'a bağlanmaz ve politika DEĞERLENDİRMEZ: önizleme sabit bir
 * örnektir (`demo: true`). Kaydetme yalnız bellekte tutulur.
 */
export function createDemoParentSource(now: () => number = Date.now): ParentSource {
  let rules: PolicyRules = DEMO_RULES;
  let revision = 0;
  const history: PolicyChange[] = [];
  const status = (): PolicyAdminStatus => ({
    snapshot_version: 1,
    write_gate: "DEV_ADMIN_FILE",
    source: revision > 0 ? "PARENT_LOCAL" : "BUILTIN_DEFAULT",
    policy_status: "OK",
    base_revision: revision,
    ...(revision > 0
      ? {
          managed: {
            schema_version: 1,
            policy_id: "demo",
            revision,
            updated_at_ms: now(),
            updated_by: "DEMO",
          },
        }
      : {}),
    rules,
    ...(history[0] ? { last_request: history[0] } : {}),
    history: history.slice(0, 5),
    computed_at_ms: now(),
  });
  return {
    kind: "demo",
    load: () => Promise.resolve(status()),
    preview: (): Promise<PolicyPreview> =>
      Promise.resolve({
        valid: true,
        demo: true,
        computed_at_ms: now(),
        next_break_in_secs: 1500,
        evaluation: {
          version: 1,
          verdict: "ALLOWED",
          usage_allowed: true,
          enforcement: "DISPLAY_ONLY",
          day_kind: "WEEKDAY",
          weekday: 5,
          local_minute: 17 * 60 + 5,
          limit_secs: 7200,
          used_secs: 3180,
          remaining_secs: 4020,
          allowed_windows: [[960, 1200]],
          window_ends_in_secs: 10_500,
          usable_now_secs: 1500,
        },
      }),
    save: (baseRevision, next) => {
      const request_id = now();
      const ok = baseRevision === revision;
      history.unshift({
        at_ms: now(),
        request_id,
        outcome: ok ? "APPLIED" : "REJECTED_CONFLICT",
        from_revision: revision,
        to_revision: ok ? revision + 1 : revision,
        authority: "DEMO",
      });
      if (ok) {
        rules = next;
        revision += 1;
      }
      return Promise.resolve({ request_id });
    },
  };
}
