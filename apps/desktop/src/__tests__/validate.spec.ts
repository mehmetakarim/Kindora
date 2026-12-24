import { describe, expect, it } from "vitest";
import {
  MAX_RESTRICTION_REMAINING_MS,
  sanitizeRestriction,
  sanitizeScreenTime,
  sanitizeView,
} from "../agent/validate";
import { baseView, connectedView, restriction, screenTime } from "./fixtures";

describe("restriction validation", () => {
  it("accepts every well-formed state unchanged", () => {
    for (const state of ["DISABLED", "FREE", "UNAVAILABLE", "UNSUPPORTED"] as const) {
      const r = restriction({ state, detail: "not_enabled" });
      expect(sanitizeRestriction(r, 5)).toEqual(r);
    }
    const r = restriction({ state: "RESTRICTED", remaining_ms: 155_000 });
    expect(sanitizeRestriction(r, 5)).toEqual(r);
    expect(sanitizeRestriction(null, 5)).toBeNull();
    expect(sanitizeRestriction(undefined, 5)).toBeNull();
  });

  it.each([
    ["not an object", "RESTRICTED"],
    ["an array", [1, 2]],
    ["an unknown state", { state: "LOCKED", computed_at_ms: 1 }],
    ["a lower-case state", { state: "free", computed_at_ms: 1 }],
    ["a missing time", { state: "FREE" }],
    ["a negative time", { state: "FREE", computed_at_ms: -1 }],
    ["a NaN time", { state: "FREE", computed_at_ms: Number.NaN }],
    ["RESTRICTED without remaining time", { state: "RESTRICTED", computed_at_ms: 1 }],
    ["zero remaining time", { state: "RESTRICTED", remaining_ms: 0, computed_at_ms: 1 }],
    ["negative remaining time", { state: "RESTRICTED", remaining_ms: -5, computed_at_ms: 1 }],
    ["fractional remaining time", { state: "RESTRICTED", remaining_ms: 1.5, computed_at_ms: 1 }],
    ["a string remaining time", { state: "RESTRICTED", remaining_ms: "9000", computed_at_ms: 1 }],
    ["infinite remaining time", { state: "RESTRICTED", remaining_ms: Infinity, computed_at_ms: 1 }],
    [
      "remaining time above the 30 minute cap",
      { state: "RESTRICTED", remaining_ms: MAX_RESTRICTION_REMAINING_MS + 1, computed_at_ms: 1 },
    ],
    ["FREE that carries remaining time", { state: "FREE", remaining_ms: 5000, computed_at_ms: 1 }],
    ["a detail that is not a code", { state: "DISABLED", detail: "C:\\x y", computed_at_ms: 1 }],
    ["a numeric detail", { state: "DISABLED", detail: 7, computed_at_ms: 1 }],
  ])("turns %s into UNAVAILABLE, never into FREE", (_name, raw) => {
    expect(sanitizeRestriction(raw, 777)).toEqual({
      state: "UNAVAILABLE",
      detail: "invalid_view",
      computed_at_ms: 777,
    });
  });
});

describe("screen time validation", () => {
  it("accepts a real status and rejects damaged ones without inventing numbers", () => {
    expect(sanitizeScreenTime(screenTime())).toEqual(screenTime());
    const broken: unknown[] = [
      null,
      "x",
      { ...screenTime(), state: "PLAYING" },
      { ...screenTime(), today: { ...screenTime().today, active_secs: -1 } },
      { ...screenTime(), today: { ...screenTime().today, active_secs: "1500" } },
      { ...screenTime(), today: null },
      { ...screenTime(), remaining_secs: Number.NaN },
      { ...screenTime(), break_phase: "PARTY" },
      { ...screenTime(), notices: [{ id: 1, kind: "BREAK_STARTED" }] },
      { ...screenTime(), notices: "none" },
      { ...screenTime(), policy: { ...screenTime().policy, break_interval_secs: undefined } },
      { ...screenTime(), measurement: undefined },
      { ...screenTime(), storage: { persistent: "yes", schema_version: 1, recovered: false } },
      { ...screenTime(), break_remaining_secs: "soon" },
    ];
    for (const raw of broken) expect(sanitizeScreenTime(raw)).toBeNull();
  });
});

describe("view validation", () => {
  it("passes a connected view through", () => {
    const v = connectedView({
      screen_time: screenTime(),
      restriction: restriction({ state: "RESTRICTED", remaining_ms: 60_000 }),
    });
    expect(sanitizeView(v, 5)).toEqual(v);
  });

  it.each([
    ["null", null],
    ["a string", "connected"],
    ["an unknown link", { ...baseView(), link: "online" }],
    ["an unknown helper state", { ...baseView(), helper: "sleeping" }],
    ["a missing closing flag", { ...baseView(), closing: undefined }],
    ["a negative attempt", { ...baseView(), attempt: -1 }],
    ["a string retry time", { ...baseView(), retry_in_ms: "250" }],
    ["connected without agent info", { ...connectedView(), agent: null }],
    ["connected with damaged agent info", { ...connectedView(), agent: { version: 1 } }],
  ])("rejects %s", (_name, raw) => {
    expect(sanitizeView(raw, 5)).toBeNull();
  });

  it("never carries agent data, usage or restriction on a view that is not connected", () => {
    for (const link of ["connecting", "disconnected", "unauthorized"] as const) {
      const v = sanitizeView(
        {
          ...connectedView({
            screen_time: screenTime(),
            restriction: restriction({ state: "RESTRICTED", remaining_ms: 60_000 }),
          }),
          link,
        },
        5,
      );
      expect(v?.link).toBe(link);
      expect(v?.agent).toBeNull();
      expect(v?.screen_time).toBeNull();
      expect(v?.restriction).toBeNull();
    }
  });

  it("keeps the connection but drops damaged parts", () => {
    const v = sanitizeView(
      {
        ...connectedView(),
        screen_time: { ...screenTime(), today: "a lot" },
        restriction: { state: "RESTRICTED", computed_at_ms: 1 },
      },
      900,
    );
    expect(v?.link).toBe("connected");
    expect(v?.screen_time).toBeNull();
    expect(v?.restriction).toEqual({
      state: "UNAVAILABLE",
      detail: "invalid_view",
      computed_at_ms: 900,
    });
  });

  it("does not throw on hostile shapes", () => {
    const cyclic: Record<string, unknown> = { ...connectedView() };
    cyclic.restriction = cyclic;
    cyclic.screen_time = cyclic;
    expect(() => sanitizeView(cyclic, 1)).not.toThrow();
    expect(() => sanitizeView(Object.create(null), 1)).not.toThrow();
    expect(() => sanitizeView([connectedView()], 1)).not.toThrow();
  });
});
