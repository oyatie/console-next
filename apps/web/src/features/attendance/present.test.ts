// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { i18n, loadCatalog, LOCALES, t } from "@console/i18n";
import { beforeAll, expect, test } from "vitest";
import { koAttendanceRecords } from "../../../../../packages/i18n/src/catalogs/ko/attendance-records";
import { enAttendanceRecords } from "../../../../../packages/i18n/src/catalogs/en/attendance-records";
import type { DraftCode } from "./domain/grammar";
import { ApiError } from "./api";
import { closeCheckDetail, closeCheckLabel, closeRefusal, dateText, dayPaneHead, refusalText } from "./present";

test("every parser and cell refusal has its own copy in both locales", async () => {
  const parseCodes = {
    overtime_typed: true, entry_unreadable: true, overnight_without_marker: true,
    span_too_long: true, spans_overlap: true, status_is_derived: true,
    hours_without_times: true, excel_fraction: true, code_ambiguous: true,
    activity_not_stored: true,
    schedule_change_needed: true, already_day_off: true, no_shift_to_copy: true,
    clock_out_only_not_stored: true, leave_not_stored: true,
  } satisfies Record<DraftCode, true>;
  const codes = new Set(Object.keys(parseCodes));
  for (const file of ["grammar.rs", "mod.rs"]) {
    const source = readFileSync(new URL(`../../../../../backend/crates/attendance/domain/src/records/${file}`, import.meta.url), "utf8");
    for (const match of source.matchAll(/=> "([a-z_]+)"/g)) codes.add(match[1]!);
  }
  const previous = i18n.locale;
  try {
    for (const locale of LOCALES) {
      await loadCatalog(locale);
      i18n.set(locale);
      const catalog: Record<string, string | undefined> = locale === "ko" ? koAttendanceRecords : enAttendanceRecords;
      for (const code of codes) {
        const copy = catalog[`attendanceRecords.refusal.${code}`];
        expect(copy, `${locale}: ${code}`).toBeTruthy();
        expect(refusalText(code), `${locale}: ${code}`).toBe(copy);
      }
    }
  } finally {
    i18n.set(previous);
  }
});

test("the person-day pane head names the mode and whose day it is", async () => {
  await loadCatalog("ko");
  const person = { name: "Person", employee_number: "E-1" };
  const view = t("attendanceRecords.day.title", { date: dateText("2026-10-06") });
  expect(dayPaneHead("view", "2026-10-06", person)).toEqual({ label: view, title: view, meta: "Person E-1" });
  expect(dayPaneHead("correct", "2026-10-06", person)).toEqual({ label: t("attendanceRecords.correct.title"), title: t("attendanceRecords.correct.title"), meta: `Person · ${dateText("2026-10-06")}` });
  expect(dayPaneHead("void", "2026-10-06")).toEqual({ label: t("attendanceRecords.void.title"), title: t("attendanceRecords.void.title"), meta: undefined });
});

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

test.each([
  [{ key: "open_exceptions", ok: true, note: "0" }, "attendance.close.detail.open_exceptions"],
  [{ key: "open_exceptions", ok: false, note: "2" }, "attendance.close.detail.open_exceptions"],
  [{ key: "pending_leave", ok: true, warn: true, note: "2" }, "attendance.close.detail.pending_leave"],
  [{ key: "not_already_closed", ok: true }, "attendance.close.detail.not_already_closed"],
  [{ key: "not_already_closed", ok: false }, "attendance.close.detail.already_closed"],
  [{ key: "blocking_marks", ok: true, note: "0" }, "attendance.close.detail.blocking_marks"],
  [noSchedule, "attendance.close.detail.mark.NO_SCHEDULE"],
  [noRecord, "attendance.close.detail.mark.NO_RECORD"],
  [{ key: "blocking_marks", ok: false, note: "1", mark: "MISSING_OUT" }, "attendance.close.detail.mark.MISSING_OUT"],
] satisfies [Check, Parameters<typeof t>[0]][])("each check says under its label what it means and what to do (%o)", (check: Check, id) => {
  expect(closeCheckDetail(check)).toBe(t(id, { count: Number(check.note ?? 0) }));
  expect(closeCheckDetail(check)).not.toBe(closeCheckLabel(check));
});

test("a check this screen does not know has no line under its label", () => {
  expect(closeCheckDetail({ key: "future_check", ok: false, note: "later" })).toBeUndefined();
});
