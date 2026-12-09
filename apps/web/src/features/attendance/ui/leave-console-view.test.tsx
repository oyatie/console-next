// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test, vi } from "vitest";
import { get } from "../../../lib/query";
import {
  directoryPersonSearchQuery,
  pushLeavePromotion,
  pushLeaveRefusalNotice,
} from "../api/leave-admin";
import { parseDesignatedDates } from "../domain/leave-designated-dates";

vi.mock("../../../lib/query", async (original) => ({
  ...(await original<typeof import("../../../lib/query")>()),
  get: vi.fn(),
}));
const { postApi } = vi.hoisted(() => ({ postApi: vi.fn() }));
vi.mock("@console/api", async (original) => {
  const actual = await original<typeof import("@console/api")>();
  return { ...actual, api: { POST: postApi } };
});

afterEach(() => {
  postApi.mockReset();
  vi.mocked(get).mockReset();
});

test("parseDesignatedDates parses comma/whitespace separated ISO dates and rejects invalid tokens", () => {
  expect(parseDesignatedDates("2026-11-10, 2026-11-11 2026-11-10")).toEqual({
    dates: ["2026-11-10", "2026-11-11"],
    valid: true,
  });
  expect(parseDesignatedDates("   ")).toEqual({ dates: [], valid: true });
  expect(parseDesignatedDates("2026-11-10, 11/12/2026")).toEqual({ dates: [], valid: false });
});

test("directoryPersonSearchQuery performs a targeted search instead of an unbounded 200-row scan", () => {
  directoryPersonSearchQuery("Alex Kim");
  expect(get).toHaveBeenCalledWith("/api/v1/directory/people", {
    params: { query: { search: "Alex Kim", limit: 20, include_inactive: false } },
  });
});

test("pushLeavePromotion and pushLeaveRefusalNotice send track, leave_period_end, and round-2 designated_dates", async () => {
  postApi.mockResolvedValue({ data: { id: "p1" }, response: new Response(null, { status: 200 }) });

  await pushLeavePromotion({
    branch_id: "b1",
    target_user_id: "u1",
    target_employee_id: "e1",
    target_name: "Alex Kim",
    round: 2,
    track: "annual",
    leave_period_end: "2026-12-31",
    designated_dates: ["2026-11-10", "2026-11-11"],
  });
  expect(postApi).toHaveBeenLastCalledWith("/api/v1/leave/promotions", {
    body: {
      branch_id: "b1",
      target_user_id: "u1",
      target_employee_id: "e1",
      target_name: "Alex Kim",
      round: 2,
      track: "annual",
      leave_period_end: "2026-12-31",
      designated_dates: ["2026-11-10", "2026-11-11"],
    },
  });

  await pushLeaveRefusalNotice({
    branch_id: "b1",
    target_user_id: "u1",
    target_employee_id: "e1",
    target_name: "Alex Kim",
    track: "first_year_late",
    leave_period_end: "2026-12-31",
  });
  expect(postApi).toHaveBeenLastCalledWith("/api/v1/leave/refusal-notices", {
    body: {
      branch_id: "b1",
      target_user_id: "u1",
      target_employee_id: "e1",
      target_name: "Alex Kim",
      track: "first_year_late",
      leave_period_end: "2026-12-31",
    },
  });
});
