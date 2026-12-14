// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { ApiError } from "../api";
import { closeCheckLabel, closeRefusal } from "./close-checks";

type Check = Parameters<typeof closeCheckLabel>[0];

beforeAll(() => loadCatalog("ko"));

const noSchedule: Check = { key: "blocking_marks", ok: false, note: "90", mark: "NO_SCHEDULE" };
const noRecord: Check = { key: "blocking_marks", ok: false, note: "3", mark: "NO_RECORD" };

test("a blocking mark is named with its count in the timesheet", () => {
  expect(closeCheckLabel(noSchedule)).toBe(t("attendance.close.check.mark", { mark: t("attendanceRecords.mark.NO_SCHEDULE"), count: 90 }));
});

test.each([
  [{ key: "open_exceptions", ok: true, note: "0" }, "attendance.close.check.open_exceptions"],
  [{ key: "pending_leave", ok: true, warn: true, note: "2" }, "attendance.close.check.pending_leave"],
  [{ key: "not_already_closed", ok: true }, "attendance.close.check.not_already_closed"],
  [{ key: "not_already_closed", ok: false }, "attendance.close.check.already_closed"],
  [{ key: "blocking_marks", ok: true, note: "0" }, "attendance.close.check.blocking_marks"],
] satisfies [Check, Parameters<typeof t>[0]][])("each check reads as what it checks, never its key or bare count (%o)", (check: Check, id) => {
  expect(closeCheckLabel(check)).toBe(t(id, { count: Number(check.note ?? 0) }));
  expect(closeCheckLabel(check)).not.toBe(check.note ?? check.key);
});

test("an unknown check falls back to what the server sent", () => {
  expect(closeCheckLabel({ key: "future_check", ok: false, note: "later" })).toBe("later");
  expect(closeCheckLabel({ key: "pending_leave", ok: true, note: "1 pending" })).toBe("1 pending");
});

test("a refused close names every check that held it", () => {
  const error = new ApiError(409, "close_blocked", "", [], undefined, true, [], { details: { checks: [noRecord, noSchedule] } });
  const text = closeRefusal(error)("close_blocked");
  expect(text).toBe(t("attendance.close.refused", { checks: [closeCheckLabel(noRecord), closeCheckLabel(noSchedule)].join(", ") }));
  expect(text).toContain(t("attendanceRecords.mark.NO_RECORD"));
  expect(closeRefusal(error)("conflict")).toBeUndefined();
  expect(closeRefusal(new ApiError(409, "close_blocked", ""))("close_blocked")).toBeUndefined();
});
