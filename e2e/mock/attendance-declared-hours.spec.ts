// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { attendanceBoardScreens } from "../states/attendance";
import { test } from "../locale-fixture";
import { screenAccess } from "./fixtures";
import { mockRoute } from "./route";
import { saeonAdminToken, saeonAdminUser } from "./saeon";
import { saeonAttendanceMonthGrid, saeonAttendancePersonMonth, saeonAttendanceScheduleTree } from "./attendance-saeon";
import { enableConsole } from "./saeon-mod5-6";
import { mockScreen } from "./screen";

type S = components["schemas"];

test.beforeAll(() => loadCatalog("ko"));

const WORK_DAY = "2026-10-06";
const REST_DAY = "2026-10-17";
// The console style shows dates as ISO days.
const dateText = (d: string) => fmtDate(d, { weekday: "short", style: "iso" });
const none = { blocking: 0, decision: 0, info: 0 };
const zero = { plain: 0, night: 0, overtime: 0, overtime_night: 0, holiday: 0, holiday_night: 0, holiday_overtime: 0, holiday_overtime_night: 0 };

/** The month with hours entry released, both days emptied, and a server that reads 10h as 8h and 2h overtime. */
async function setup(page: Page) {
  await enableConsole(page, "light");
  await mockScreen(page, attendanceBoardScreens[0]!, "populated");
  const grid = saeonAttendanceMonthGrid();
  const empty = (date: string) => date === WORK_DAY || date === REST_DAY;
  for (const row of grid.rows) row.cells = row.cells.map((c) => (empty(c.date) ? { date: c.date, plan_kind: c.plan_kind, recognised: 0, unrecognised: 0, not_worked: 0, marks: [] } : c));
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonAdminToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonAdminUser() });
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: screenAccess("/attendance") });
  await mockRoute(page, "get", "/api/v1/release-toggles", { status: 200, json: { enabled: ["attendance-declared-hours"] } });
  await mockRoute(page, "get", "/api/v1/attendance/schedule/tree", { status: 200, json: saeonAttendanceScheduleTree() });
  await mockRoute(page, "get", "/api/v1/attendance/month", { status: 200, json: grid });
  await mockRoute(page, "get", "/api/v1/attendance/people/{employee_id}/month", (req) => {
    const m = saeonAttendancePersonMonth(new URL(req.url()).pathname.split("/").at(-2)!, "2026-10");
    m.days = m.days.map((d) => (empty(d.date) ? { ...d, entry: undefined } : d));
    return { status: 200, json: m };
  });
  await mockRoute(page, "post", "/api/v1/attendance/entries/preview", (req) => {
    const cell = (req.postDataJSON() as { cells: { employee_id: string; work_date: string }[] }).cells[0]!;
    const kind = cell.work_date === REST_DAY ? "REST_DAY" : "WORK";
    const json: S["AttendanceSavePreview"] = {
      cells: [{ employee_id: cell.employee_id, work_date: cell.work_date, status: "OK", after: { date: cell.work_date, plan: { kind, holiday_work: kind !== "WORK" }, marks: [],
        recognition: { recorded: 600, recognised: 480, regular: 480, approved: 0, outside_scheduled: 120, excess_open: 120, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 },
        planned_vs_actual: { scheduled_minutes: 480, actual_worked_minutes: 600, overtime_minutes: 120, night_minutes: 0, holiday_minutes: 0, variance_minutes: 120, source_provenance: "MANUAL:PAPER_SHEET", buckets: { ...zero, plain: 480, overtime: 120 } } } }],
      ok: 1, unchanged: 0, refused: 0, conflicts: 0, closes: none, opens: none,
    };
    return { status: 200, json };
  });
  // The receipt names the split, and on the rest day the holiday hours it counted as work.
  const sent: unknown[] = [];
  await mockRoute(page, "post", "/api/v1/attendance/entries", (req) => {
    const body = req.postDataJSON() as { cells: { employee_id: string; work_date: string; hours?: Record<string, number> }[] };
    sent.push(body);
    const { employee_id, work_date, hours } = body.cells[0]!;
    const adjusted: S["AttendanceSaveAdjustment"][] = [{ employee_id, work_date, kind: "SPLIT", minutes: 120 }, ...(hours?.holiday ? [{ employee_id, work_date, kind: "REST_DAY_NOT_HOLIDAY", minutes: hours.holiday }] : [])];
    const json: S["AttendanceSaveReceipt"] = { batch_id: "00000000-0000-4000-8950-000000000009", saved: 1, unchanged: 0, closes: none, opens: none, adjusted };
    return { status: 201, json };
  });
  return { row: grid.rows[0]!, sent };
}

async function recordTenHours(page: Page, name: string, date: string, holiday: boolean) {
  await page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true }).getByRole("gridcell", { name: new RegExp(`^${name} ${date}`) }).click();
  await page.keyboard.press("p");
  await page.getByRole("button", { name: t("attendance.hours.open"), exact: true }).click();
  await page.getByRole("textbox", { name: new RegExp(`^${t("attendance.hours.line.label", { n: 1 })}`) }).fill("10h");
  if (holiday) await page.getByRole("list", { name: t("attendance.hours.line.chips", { n: 1 }) }).getByRole("button", { name: t("attendance.hours.flag.holiday") }).click();
  // The server's preview moves the 2h past the day's limit into overtime before the commit.
  await expect(page.getByText(t("attendance.hours.split"))).toBeVisible();
  await page.getByRole("radio", { name: t("attendanceRecords.evidence.PAPER_SHEET"), exact: true }).locator("xpath=ancestor::label[1]").click();
  await page.getByRole("button", { name: `${t("attendance.hours.noun")} ${t("composer.verb.record")}`, exact: true }).click();
}

test("hours typed on an empty work day are recorded and the receipt names the split", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { row, sent } = await setup(page);
  await page.goto("/attendance?month=2026-10");
  await recordTenHours(page, row.name, WORK_DAY, false);
  const date = dateText(WORK_DAY);
  const whose = t("attendance.hours.adjusted.whose", { name: row.name, date });
  await expect(page.getByText([t("attendance.hours.done", { name: row.name, date }), t("attendance.hours.adjusted.split", { date: whose, minutes: "2:00" })].join(" · "), { exact: true })).toBeVisible();
  expect(sent).toEqual([{ cells: [{ employee_id: row.employee_id, work_date: WORK_DAY, value: "", hours: { plain: 600 } }], source: "MANUAL", evidence: { kind: "PAPER_SHEET" } }]);
});

test("holiday hours typed on a rest day are kept as typed and the receipt says a rest day is not a holiday", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const { row, sent } = await setup(page);
  await page.goto("/attendance?month=2026-10");
  await recordTenHours(page, row.name, REST_DAY, true);
  const date = dateText(REST_DAY);
  const whose = t("attendance.hours.adjusted.whose", { name: row.name, date });
  await expect(page.getByText([
    t("attendance.hours.done", { name: row.name, date }),
    t("attendance.hours.adjusted.split", { date: whose, minutes: "2:00" }),
    t("attendance.hours.adjusted.restDay", { date: whose, minutes: "10:00" }),
  ].join(" · "), { exact: true })).toBeVisible();
  expect(sent).toEqual([{ cells: [{ employee_id: row.employee_id, work_date: REST_DAY, value: "", hours: { holiday: 600 } }], source: "MANUAL", evidence: { kind: "PAPER_SHEET" } }]);
});
