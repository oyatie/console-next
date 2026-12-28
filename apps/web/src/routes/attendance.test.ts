// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";
import { attendanceRoutes } from "./attendance";

const validate = attendanceRoutes[0]!.options.validateSearch as (search: Record<string, unknown>) => { tab?: string; date?: string; at?: string; month?: string; wp?: string };
test.each(["day", "month", "week", "leave", "schedule", "issues", "close", "overtime"])("attendance accepts the %s URL view and preserves coordinates", tab => {
  expect(validate({ tab, date: "2026-10-04", month: "2026-09", wp: "workplace" })).toMatchObject({ tab, date: "2026-10-04", month: "2026-09", wp: "workplace" });
});
test.each([undefined, "unknown"])("attendance falls back to month for %s", tab => {
  expect(validate({ tab }).tab ?? "month").toBe("month");
});

test("attendance preserves mark filters for server validation and drops non-strings", () => {
  expect(validate({ tab: "day", mark: "MISSING_OUT", wp: "workplace" })).toMatchObject({ mark: "MISSING_OUT", wp: "workplace" });
  expect(validate({ mark: ["MISSING_OUT"] })).not.toMatchObject({ mark: ["MISSING_OUT"] });
});

test("attendance keeps a time of day and drops anything else", () => {
  expect(validate({ tab: "day", at: "23:30" })).toMatchObject({ at: "23:30" });
  for (const at of ["24:00", "9:30", "23:60", 930]) expect(validate({ tab: "day", at }).at).toBeUndefined();
});

for (const signedIn of [true, false]) test.each(["arrives", "is lost"])(`the page's code is asked for ${signedIn ? "at once" : "only when somebody signs in"}, beside the access read: it %s`, async outcome => {
  vi.resetModules();
  const asked = vi.fn(), handled = vi.fn();
  const listeners = new Set<() => void>();
  const session = { token: signedIn ? "token" : null, subscribe: (listener: () => void) => { listeners.add(listener); return () => void listeners.delete(listener); } };
  vi.doMock("@console/api", async original => ({ ...await original<typeof import("@console/api")>(), session }));
  vi.doMock("../features/attendance/ui/attendance-page", () => {
    asked();
    if (outcome === "is lost") throw new TypeError("Failed to fetch dynamically imported module");
    return {};
  });
  vi.stubGlobal("consoleChunkGuard", { handled, recover: () => { throw new Error("A code file nobody waits for yet must not reload the page"); } });
  try {
    await import("./attendance-screen");
    if (!signedIn) {
      for (const listener of listeners) listener();
      await new Promise(resolve => setTimeout(resolve, 50));
      expect(asked).not.toHaveBeenCalled();
      session.token = "token";
      for (const listener of listeners) listener();
    }
    await vi.waitFor(() => expect(asked).toHaveBeenCalledTimes(1));
    await vi.waitFor(() => expect(handled).toHaveBeenCalledTimes(outcome === "is lost" ? 1 : 0));
  } finally {
    vi.unstubAllGlobals();
    vi.doUnmock("@console/api");
    vi.doUnmock("../features/attendance/ui/attendance-page");
  }
});
