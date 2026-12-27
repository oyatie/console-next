// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { i18n, loadCatalog, LOCALES, t } from "@console/i18n";
import { beforeAll, expect, test } from "vitest";
import { koAttendanceRecords } from "../../../../../packages/i18n/src/catalogs/ko/attendance-records";
import { enAttendanceRecords } from "../../../../../packages/i18n/src/catalogs/en/attendance-records";
import type { DraftCode } from "./domain/grammar";
import { ApiError } from "./api";
import { adjustedText, boardGroupMeta, closeCheckDetail, closeCheckLabel, closeRefusal, dateText, dayPaneHead, entryText, heldOn, refusalText, subjectsLabel, toneCounts } from "./present";

test("every parser and cell refusal has its own copy in both locales", async () => {
  const parseCodes = {
    overtime_typed: true, entry_unreadable: true, overnight_without_marker: true,
    span_too_long: true, spans_overlap: true, break_in_minutes: true, break_outside_times: true, entry_too_long: true, status_is_derived: true,
    hours_without_times: true, excel_fraction: true, code_ambiguous: true,
    activity_not_stored: true,
    schedule_change_needed: true, already_day_off: true, no_shift_to_copy: true,
    clock_out_only_not_stored: true, leave_not_stored: true,
    clock_without_end: true, hours_over_day: true, night_exceeds_hours: true, declared_contradicts_plan: true,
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

test("a day recorded as hours names its hours, words and missing clock times, and a missing schedule only informs", async () => {
  await loadCatalog("ko");
  const declared = (hours: string) => t("attendanceRecords.entry.declared", { hours });
  expect(entryText({ kind: "DECLARED", segments: [], declared: { plain: 480, overtime: 60, overtime_night: 60 } }))
    .toBe(declared(`8h+2 ${t("attendanceRecords.entry.declaredNight", { hours: "1h" })}`));
  expect(entryText({ kind: "DECLARED", segments: [], declared: { holiday: 300 } }))
    .toBe(declared(`5h ${t("attendanceRecords.entry.declaredHoliday")}`));
  expect(entryText({ kind: "SOMETHING_NEW", segments: [] })).toBe("SOMETHING_NEW");
  expect(toneCounts(["NO_SCHEDULE", "UNAPPROVED_EXCESS"], true)).toEqual({ blocking: 0, decision: 1, info: 1 });
  expect(toneCounts(["NO_SCHEDULE"])).toEqual({ blocking: 1, decision: 0, info: 0 });
});

test("what a day holds before a paste is its draft, else its record with the minutes beside its hours", async () => {
  await loadCatalog("en");
  expect(heldOn(undefined, undefined)).toBeUndefined();
  const times = { kind: "TIMES" as const, segments: [{ start: 540, end: 1080 }] };
  expect(heldOn(times, undefined)!.text).toBe(entryText(times));
  expect(heldOn(times, undefined)!.same("0900-1800")).toBe(true);
  expect(heldOn(times, undefined)!.same("9-19")).toBe(false);
  // A break typed with the times is part of what the day says.
  const rested = heldOn({ ...times, break_minutes: 0 }, undefined)!;
  expect(rested.text).toBe(entryText({ ...times, break_minutes: 0 }));
  expect([rested.same("9-18/0"), rested.same("9-18"), rested.same("9-18/60"), heldOn(times, undefined)!.same("9-18/0")]).toEqual([true, false, false, false]);
  // A draft is what the clerk typed, letter for letter.
  // A break the save added is shown as one, and times without a break say the same day.
  const added = heldOn({ ...times, break_minutes: 60, break_added: true }, undefined)!;
  expect([added.text === entryText({ ...times, break_minutes: 60, break_added: true }), added.text === entryText({ ...times, break_minutes: 60 }), added.same("9-18")]).toEqual([true, false, true]);
  expect(heldOn(times, "8-17")).toMatchObject({ text: "8-17" });
  expect(heldOn(times, "8-17")!.same("9-18")).toBe(false);
  // Minutes late were typed beside the hours: the same hours without them are not the same day.
  const late = heldOn({ kind: "DECLARED", declared: { plain: 450, late: 30 } }, undefined)!;
  expect(late.text).toContain(t("attendance.hours.extra.late"));
  expect(late.same("7.5h")).toBe(false);
  expect(heldOn({ kind: "DECLARED", declared: { plain: 450 } }, undefined)!.same("7.5h")).toBe(true);
});

test("a save receipt names the person and day the server split, gave a break or read holiday work on a rest day as work", async () => {
  await loadCatalog("ko");
  const KIM = "00000000-0000-4000-8000-000000000001";
  const LEE = "00000000-0000-4000-8000-000000000002";
  const nameOf = (id: string) => ({ [KIM]: "Kim" })[id];
  const on = (name: string | undefined, d: string) => (name ? t("attendance.hours.adjusted.whose", { name, date: dateText(d) }) : dateText(d));
  expect(adjustedText(undefined, nameOf)).toEqual([]);
  const day = (employee_id: string, work_date: string, kind: string, minutes: number) => ({ employee_id, work_date, kind, minutes });
  expect(
    adjustedText([day(KIM, "2026-10-06", "SPLIT", 120), day(KIM, "2026-10-06", "BREAK_ADDED", 60), day(LEE, "2026-10-10", "REST_DAY_NOT_HOLIDAY", 600), day(KIM, "2026-10-07", "LATER_KIND", 30)], nameOf),
  ).toEqual([
    t("attendance.hours.adjusted.split", { date: on("Kim", "2026-10-06"), minutes: "2:00" }),
    t("attendance.hours.adjusted.break", { date: on("Kim", "2026-10-06"), minutes: "1:00" }),
    // A person the screen cannot name is left unnamed, never shown as an id.
    t("attendance.hours.adjusted.restDay", { date: on(undefined, "2026-10-10"), minutes: "10:00" }),
  ]);
  expect(on("Kim", "2026-10-06")).toContain("Kim");
  expect(t("attendance.hours.adjusted.restDay", { date: "10/10", minutes: "10:00" })).not.toBe("attendance.hours.adjusted.restDay");
  // A large save names five changes and counts the rest.
  const many = ["01", "02", "03", "04", "05", "06", "07"].map((d) => day(KIM, `2026-10-${d}`, "SPLIT", 60));
  const note = adjustedText(many, nameOf);
  expect(note).toHaveLength(6);
  expect(note[4]).toBe(t("attendance.hours.adjusted.split", { date: on("Kim", "2026-10-05"), minutes: "1:00" }));
  expect(note[5]).toBe(t("attendance.hours.adjusted.more", { n: 2 }));
  expect(note[5]).toContain("2");
  expect(adjustedText(many.slice(0, 5), nameOf)).toHaveLength(5);
});
