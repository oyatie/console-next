// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { useRequestValues } from "./use-request-values";

const seen = vi.hoisted(() => ({ readable_at: undefined as string | undefined, refetch: vi.fn(), leave: undefined as (() => void) | undefined }));
vi.mock("react", async original => ({ ...await original<typeof import("react")>(), useEffect: (effect: () => (() => void) | undefined) => { seen.leave = effect(); } }));
vi.mock("@tanstack/react-query", async original => ({
  ...await original<typeof import("@tanstack/react-query")>(),
  useQuery: () => ({ data: { changes: [], readable_at: seen.readable_at }, refetch: seen.refetch }),
}));
beforeEach(() => { vi.useFakeTimers({ now: new Date("2026-12-28T05:00:00Z") }); seen.refetch.mockClear(); });
afterEach(() => void vi.useRealTimers());
const minutes = (n: number) => vi.advanceTimersByTime(n * 60_000);

test("values masked by the hourly limit are read once more when the limit has passed", () => {
  seen.readable_at = "2026-12-28T05:20:00Z";
  useRequestValues("r-1", true);
  minutes(20);
  expect(seen.refetch).not.toHaveBeenCalled();
  minutes(1);
  expect(seen.refetch).toHaveBeenCalledOnce();
  minutes(60);
  expect(seen.refetch).toHaveBeenCalledOnce();
});

test("values that are shown, and a request that is left, are not read again", () => {
  seen.readable_at = undefined;
  useRequestValues("r-1", true);
  seen.readable_at = "2026-12-28T05:20:00Z";
  useRequestValues("r-1", true);
  seen.leave!();
  minutes(60);
  expect(seen.refetch).not.toHaveBeenCalled();
});
