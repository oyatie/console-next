// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";
import { attendanceRoutes } from "./attendance";

const validate = attendanceRoutes[0]!.options.validateSearch as (search: Record<string, unknown>) => { tab?: string; date?: string; month?: string; wp?: string };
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

test.each(["arrives", "is lost"])("the page's code is asked for beside the access read, not after its answer: it %s", async outcome => {
  vi.resetModules();
  const asked = vi.fn();
  vi.doMock("../features/attendance/ui/attendance-page", () => {
    asked();
    if (outcome === "is lost") throw new TypeError("Failed to fetch dynamically imported module");
    return {};
  });
  const handled = vi.fn();
  vi.stubGlobal("consoleChunkGuard", { handled, recover: vi.fn(() => { throw new Error("A code file nobody waits for yet must not reload the page"); }) });
  try {
    await import("./attendance-screen");
    await vi.waitFor(() => expect(asked).toHaveBeenCalled());
    await vi.waitFor(() => expect(handled).toHaveBeenCalledTimes(outcome === "is lost" ? 1 : 0));
  } finally {
    vi.unstubAllGlobals();
    vi.doUnmock("../features/attendance/ui/attendance-page");
  }
});
