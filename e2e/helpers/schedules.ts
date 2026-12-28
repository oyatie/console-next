// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Locator, type Page } from "@playwright/test";
import { t } from "@console/i18n";
import { chooseRadio } from "../flows";
import { openSchedule, openScheduleView } from "./attendance";
import { words } from "./first-month";
import { chooseWorkbook, confirmImportColumns } from "./import";
import { titled, workbook } from "./import-layouts";
import { fillDate } from "../sheet";

type Staff = Parameters<typeof titled>[2];

/** The customer's own staff list, read and taken over in one go. */
export async function importStaff(admin: Page, staff: Staff) {
  await chooseWorkbook(admin, "staff.xlsx", await workbook([titled("Staff", "Staff list", staff)]));
  await admin.getByRole("button", { name: t("import.preview"), exact: true }).click();
  await confirmImportColumns(admin);
  await admin.getByRole("button", { name: t("import.dryRun"), exact: true }).click();
  await admin.getByRole("button", { name: t("import.apply", { insert: staff.length, update: 0 }), exact: true }).click();
  await expect(admin.getByRole("heading", { name: t("import.done.title") })).toBeVisible({ timeout: 60_000 });
}

/** A text whose date, given as @, may read any way. */
export const dated = (text: string) => new RegExp(text.split("@").map((part) => words(part).source).join(".+"));
export const box = (scope: Locator, label: string) => scope.getByRole("textbox", { name: new RegExp(`^${label}`) });
export const press = (scope: Locator | Page, name: string) => scope.getByRole("button", { name, exact: true }).click();
export const weekday = (form: Locator, i: 0 | 1 | 2 | 3 | 4 | 5 | 6) => form.getByRole("group", { name: t(`attendancePatterns.weekday.${i}`), exact: true });
export const slot = (form: Locator, n: number) => form.getByRole("group", { name: t("attendancePatterns.slots.nth", { n }), exact: true });

/** The form of a new work pattern with its name, kind and holiday rule. */
export async function newPattern(admin: Page, name: string, kind: "WEEKLY" | "ROTATION") {
  await openSchedule(admin);
  await openScheduleView(admin, "types");
  await admin.getByRole("button", { name: t("attendancePatterns.types.add"), exact: true }).first().click();
  const form = admin.getByRole("dialog", { name: t("attendancePatterns.types.add") });
  await box(form, t("attendancePatterns.pattern.name")).fill(name);
  await chooseRadio(form, new RegExp(`^${t(`attendancePatterns.kind.${kind}`)}`));
  await chooseRadio(form, new RegExp(`^${t(`attendancePatterns.holidayRule.${kind === "WEEKLY" ? "OFF" : "WORK"}`)}`));
  return form;
}

export const dayKind = (day: Locator, kind: "WORK" | "REST_DAY" | "WEEKLY_HOLIDAY") => day.getByText(t(`attendance.dayKind.${kind}`), { exact: true }).click();

/** A day the short way: both times in one field, all breaks in the other. */
export async function typeDay(day: Locator, hours: string, breaks: string) {
  await box(day, t("attendancePatterns.day.start")).fill(hours);
  await box(day, t("attendancePatterns.day.breakStart", { n: 1 })).fill(breaks);
  await box(day, t("attendancePatterns.day.breakStart", { n: 1 })).blur();
}

/** Adds the pattern and expects its line in the list, with the week it makes. */
export async function addPattern(form: Locator, admin: Page, name: string, week: string) {
  await press(form, t("attendancePatterns.pattern.commit", { name }));
  await expect(admin.getByRole("table", { name: t("attendancePatterns.types.title") }).getByRole("row").filter({ hasText: name })).toContainText(week);
}

/** Gives a pattern as the normal schedule from a date, after the server said how many people it changes. */
export async function assign(admin: Page, pattern: string, from: string, people: number, crews: Record<string, string> = {}) {
  const form = admin.getByRole("dialog", { name: t("attendanceSchedule.assign.title") });
  await form.getByRole("combobox", { name: words(t("attendanceSchedule.assign.pattern")) }).selectOption({ label: pattern });
  await fillDate(form, from, t("attendanceSchedule.assign.from"));
  await chooseRadio(form, words(t("attendance.reason.STANDARD")));
  for (const [name, first] of Object.entries(crews)) await fillDate(form, first, t("attendanceSchedule.assign.rotationFor", { name }).replace(/[()]/g, "\\$&"));
  await expect(form.getByText(words(t("attendanceSchedule.preview.moved", { count: people, pattern })))).toBeVisible();
  await form.getByRole("button", { name: dated(t("attendanceSchedule.assign.commit", { count: people, date: "@" })) }).click();
  await expect(form).toBeHidden();
}
