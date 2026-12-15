// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { i18n, loadCatalog, LOCALES, t } from "@console/i18n";
import { beforeAll, expect, test } from "vitest";
import { koAttendanceRecords } from "../../../../../packages/i18n/src/catalogs/ko/attendance-records";
import { enAttendanceRecords } from "../../../../../packages/i18n/src/catalogs/en/attendance-records";
import type { DraftCode } from "./domain/grammar";
import { ApiError } from "./api";
import { boardGroupMeta, closeCheckDetail, closeCheckLabel, closeRefusal, dateText, dayPaneHead, refusalText, subjectsLabel } from "./present";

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

test("a blocking mark is named with its count in the month timesheet", () => {
  expect(closeCheckLabel(noSchedule)).toBe(t("attendanceClose.check.mark", { mark: t("attendanceRecords.mark.NO_SCHEDULE"), count: 90 }));
});

test("a blocking mark counts person-days and names the grid as the grid names itself", async () => {
  expect(closeCheckLabel(noSchedule)).toContain(t("attendanceRecords.grid.label"));
  expect(closeCheckLabel({ key: "blocking_marks", ok: true, note: "0" })).toContain(t("attendanceRecords.grid.label"));
  const previous = i18n.locale;
  try {
    await loadCatalog("en");
    i18n.set("en");
    expect(closeCheckLabel(noSchedule)).toBe("No schedule in the month timesheet: 90 person-days");
    expect(closeCheckLabel({ ...noRecord, note: "1" })).toBe("No record in the month timesheet: 1 person-day");
  } finally {
    i18n.set(previous);
  }
});

test.each([
  [{ key: "open_exceptions", ok: true, note: "0" }, "attendanceClose.check.open_exceptions"],
  [{ key: "pending_leave", ok: true, warn: true, note: "2" }, "attendanceClose.check.pending_leave"],
  [{ key: "not_already_closed", ok: true }, "attendanceClose.check.not_already_closed"],
  [{ key: "not_already_closed", ok: false }, "attendanceClose.check.already_closed"],
  [{ key: "blocking_marks", ok: true, note: "0" }, "attendanceClose.check.blocking_marks"],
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
  expect(text).toBe(t("attendanceClose.refused", { checks: [closeCheckLabel(noRecord), closeCheckLabel(noSchedule)].join(", ") }));
  expect(text).toContain(t("attendanceRecords.mark.NO_RECORD"));
  expect(closeRefusal(error)("conflict")).toBeUndefined();
  expect(closeRefusal(new ApiError(409, "close_blocked", ""))("close_blocked")).toBeUndefined();
});

test.each([
  [{ key: "open_exceptions", ok: true, note: "0" }, "attendanceClose.detail.open_exceptions"],
  [{ key: "open_exceptions", ok: false, note: "2" }, "attendanceClose.detail.open_exceptions"],
  [{ key: "pending_leave", ok: true, warn: true, note: "2" }, "attendanceClose.detail.pending_leave"],
  [{ key: "not_already_closed", ok: true }, "attendanceClose.detail.not_already_closed"],
  [{ key: "not_already_closed", ok: false }, "attendanceClose.detail.already_closed"],
  [{ key: "blocking_marks", ok: true, note: "0" }, "attendanceClose.detail.blocking_marks"],
  [noSchedule, "attendanceClose.detail.mark.NO_SCHEDULE"],
  [noRecord, "attendanceClose.detail.mark.NO_RECORD"],
  [{ key: "blocking_marks", ok: false, note: "1", mark: "MISSING_OUT" }, "attendanceClose.detail.mark.MISSING_OUT"],
] satisfies [Check, Parameters<typeof t>[0]][])("each check says under its label what it means and what to do (%o)", (check: Check, id) => {
  expect(closeCheckDetail(check)).toBe(t(id, { count: Number(check.note ?? 0) }));
  expect(closeCheckDetail(check)).not.toBe(closeCheckLabel(check));
});

test("a check this screen does not know has no line under its label", () => {
  expect(closeCheckDetail({ key: "future_check", ok: false, note: "later" })).toBeUndefined();
});

test("the day board sets people on a leave of absence apart from its head count and its group lines", async () => {
  const group = { people: 17, normal: 13, no_schedule: 1, marks: { blocking: 1, decision: 0, info: 0 } };
  const previous = i18n.locale;
  try {
    await loadCatalog("en");
    i18n.set("en");
    expect(boardGroupMeta({ ...group, on_leave: 1 })).toBe("17 people · normal 13 · no schedule 1 · ▲1 blocking · 1 on leave of absence, not counted");
    expect(boardGroupMeta(group)).toBe("17 people · normal 13 · no schedule 1 · ▲1 blocking");
    expect(boardGroupMeta({ ...group, rest: 2, on_leave: 1 })).toBe("17 people · normal 13 · no schedule 1 · ▲1 blocking · days off 2 · 1 on leave of absence, not counted");
    expect(boardGroupMeta({ ...group, people: 0, normal: 0, no_schedule: 0, marks: { blocking: 0, decision: 0, info: 0 }, on_leave: 3 })).toBe("3 on leave of absence, not counted");
    expect(subjectsLabel("Employees", 4)).toBe("Employees · 4 on leave of absence, not counted");
    expect(subjectsLabel("Employees", undefined)).toBe("Employees");
  } finally {
    i18n.set(previous);
  }
});
