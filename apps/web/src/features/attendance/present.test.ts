// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { i18n, loadCatalog, LOCALES, t } from "@console/i18n";
import { expect, test } from "vitest";
import { koAttendanceRecords } from "../../../../../packages/i18n/src/catalogs/ko/attendance-records";
import { enAttendanceRecords } from "../../../../../packages/i18n/src/catalogs/en/attendance-records";
import type { DraftCode } from "./domain/grammar";
import { adjustedText, dateText, dayPaneHead, entryText, refusalText, toneCounts } from "./present";

test("every parser and cell refusal has its own copy in both locales", async () => {
  const parseCodes = {
    overtime_typed: true, entry_unreadable: true, overnight_without_marker: true,
    span_too_long: true, spans_overlap: true, status_is_derived: true,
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

test("a day recorded as hours names its hours, words and missing clock times, and a missing schedule only informs", async () => {
  await loadCatalog("ko");
  const declared = (hours: string) => t("attendanceRecords.entry.declared", { hours });
  expect(entryText("DECLARED", [], { plain: 480, overtime: 60, overtime_night: 60 }))
    .toBe(declared(`8h+2 ${t("attendanceRecords.entry.declaredNight", { hours: "1h" })}`));
  expect(entryText("DECLARED", [], { holiday: 300 }))
    .toBe(declared(`5h ${t("attendanceRecords.entry.declaredHoliday")}`));
  expect(entryText("SOMETHING_NEW", [])).toBe("SOMETHING_NEW");
  expect(toneCounts(["NO_SCHEDULE", "UNAPPROVED_EXCESS"], true)).toEqual({ blocking: 0, decision: 1, info: 1 });
  expect(toneCounts(["NO_SCHEDULE"])).toEqual({ blocking: 1, decision: 0, info: 0 });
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
