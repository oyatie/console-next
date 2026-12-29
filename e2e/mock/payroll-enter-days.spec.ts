// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { reasonLabel } from "../../apps/web/src/lib/reason-codes";
import { domainText } from "../../apps/web/src/reference/periods/present";
import { expectAxe, fits } from "../a11y";
import { test } from "../locale-fixture";
import { payrollScreens } from "../states/payroll";
import { saeonAttendanceMonthGrid, saeonAttendancePersonMonth, saeonAttendanceScheduleTree } from "./attendance-saeon";
import { failure, id, modules, screenAccess } from "./fixtures";
import { mockRoute } from "./route";
import { saeonAdminToken, saeonAdminUser, saeonPayGroups, saeonPayrollRunDetail } from "./saeon";
import { enableConsole } from "./saeon-mod5-6";
import { mockScreen } from "./screen";

type S = components["schemas"];

const LOCK = id(900);
const [FIRST, LAST] = ["2026-10-27", "2026-10-30"];

/**
 * A run that asks about four days of one person whose month is closed: by the company's lock, which this server unlocks,
 * or by their workplace alone, where only the pay group has a lock. `there`: whether they are in the timesheet
 * at all, or behind its first people with only some of their days this reader may see.
 */
async function setup(page: Page, { second = false, closedBy = "company", there = true }: { second?: boolean; closedBy?: "company" | "workplace"; there?: boolean | "later" } = {}) {
  await enableConsole(page);
  await page.addInitScript(() => Object.defineProperty(navigator.credentials, "get", {
    configurable: true,
    value: (options?: { mediation?: string }) => options?.mediation === "conditional" ? new Promise(() => {}) : Promise.resolve({ toJSON: () => ({ id: "credential" }) }),
  }));
  await mockScreen(page, payrollScreens[0], "populated");
  const detail = saeonPayrollRunDetail({ offset: 0, limit: 50 });
  const month = saeonAttendanceMonthGrid();
  const row = month.rows[1]!;
  row.cells = row.cells.map(c => c.date >= FIRST && c.date <= LAST ? { date: c.date, plan_kind: "WORK", recognised: 0, unrecognised: 0, not_worked: 0, marks: ["NO_RECORD"] } : c);
  let lock: S["PeriodLock"] = { id: LOCK, domain: "payroll", periodStart: "2026-10-01", periodEnd: "2026-10-31", reason: "", lockedAt: "2026-10-25T09:00:00Z", active: true, unlockReviewRequired: false, ...(closedBy === "workplace" ? { payGroupId: detail.run.pay_group_id! } : {}) };
  const access = screenAccess(`/payroll/runs/${detail.run.id}`);
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", { status: 200, json: saeonAdminToken() });
  await mockRoute(page, "get", "/api/v1/users/me", { status: 200, json: saeonAdminUser() });
  await mockRoute(page, "get", "/api/v1/onboarding/modules", { status: 200, json: [...modules.ready, { key: "payroll", ready: true, unblock: null }] });
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...access, entries: ["/attendance", "/people/period-locks"].reduce((all, path) => [...all, ...screenAccess(path).entries], access.entries) } });
  await mockRoute(page, "get", "/api/v1/payroll/pay-groups", { status: 200, json: saeonPayGroups() });
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}", { status: 200, json: { ...detail, exceptions_open: 1, exceptions_total: 1 } });
  await mockRoute(page, "get", "/api/v1/payroll/runs/{id}/exceptions", { status: 200, json: { offset: 0, limit: 200, total: 1, open: 1, items: [{
    id: id(1), run_id: detail.run.id, line_id: null, employee_id: row.employee_id, employee_display_name: row.name, kind: "PRORATION", severity: "warn", status: "OPEN",
    summary_ko: "days_not_listed", resolved_by: null, resolved_at: null, resolved_reason: null, carried_from_run_id: null, created_at: "2026-11-01T00:00:00Z", amount_delta_won: null,
    detail: { uncounted_days: [{ from: FIRST, to: LAST, scheduled_minutes: 1920 }] }, linked_refs: [],
  }] } });
  await mockRoute(page, "get", "/api/v1/period-locks", () => ({ status: 200, json: { items: [lock] } }));
  await mockRoute(page, "get", "/api/v1/reason-codes", request => ({ status: 200, json: { domain: new URL(request.url()).searchParams.get("domain") ?? "", items: ["RETRO_CORRECTION", "PAYROLL_ERROR"].map(code => ({ code, system: true, requires_note: false, involuntary: false, notice_required: false, active: true, label_ko: null, label_en: null })) } }));
  await mockRoute(page, "get", "/api/v1/attendance/schedule/tree", { status: 200, json: saeonAttendanceScheduleTree() });
  let pages = 0;
  await mockRoute(page, "get", "/api/v1/attendance/month", request => {
    pages += 1;
    const more = new URL(request.url()).searchParams.has("cursor");
    const state = closedBy === "workplace" ? { state: "CLOSED" as const, lock_id: null } : lock.active ? { state: "CLOSED" as const, lock_id: LOCK } : { state: "REOPENED" as const, lock_id: LOCK, relock_at: lock.relockAt };
    const rows = month.rows.filter(r => there === true || (r === row) === (there === "later" && more)).map(r => ({ ...r, month_state: state }));
    return { status: 200, json: { ...month, rows, next_cursor: there === true || more ? null : "more" } };
  });
  // The server answers for whoever has a day this reader may see, with those days alone.
  const theirs = saeonAttendancePersonMonth(row.employee_id, "2026-10");
  await mockRoute(page, "get", "/api/v1/attendance/people/{employee_id}/month", there === "later" ? { status: 200, json: { ...theirs, days: theirs.days.filter(d => d.date >= FIRST) } } : { status: 404, json: failure("scope_not_found") });
  await mockRoute(page, "post", "/api/v1/auth/passkey/step-up/start", request => ({ status: 200, json: { ceremony_id: "ceremony", challenge: { publicKey: { challenge: "Y2hhbGxlbmdl" } }, expires_at: "2027-01-01T00:00:00Z", binding: (request.postDataJSON() as { binding: S["MobilePasskeyStepUpEnvelope"]["binding"] }).binding } }));
  const asked: { reasonCode: string; relockAt: string }[] = [];
  await mockRoute(page, "post", "/api/v1/period-locks/{lockId}/unlock", request => {
    const { reasonCode, relockAt } = request.postDataJSON() as { reasonCode: string; relockAt: string };
    asked.push({ reasonCode, relockAt });
    if (second) return { status: 202, json: { status: "PENDING_SECOND_PERSON" as const, lock, request: { id: id(901), requestedBy: id(902), reasonCode, relockAt, requestedAt: "2026-11-02T00:00:00Z" } } };
    lock = { ...lock, active: false, unlockedAt: "2026-11-02T00:00:00Z", relockAt };
    return { status: 200, json: { status: "UNLOCKED" as const, lock } };
  });
  await page.goto(`/payroll/runs/${detail.run.id}`);
  await page.getByRole("button", { name: t("payrollRun.tool.exceptions"), exact: true }).first().click();
  await page.getByRole("link", { name: t("payrollRun.exceptions.enterDays", { month: fmtMonth("2026-10") }), exact: true }).click();
  return { row, asked, pages: () => pages };
}

const commit = (page: Page) => page.getByRole("button", { name: t("periodLocks.unlock.commit"), exact: true });
const grid = (page: Page) => page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
const picked = (page: Page) => grid(page).getByRole("gridcell", { selected: true });
const unlock = (page: Page) => page.getByRole("link", { name: t("attendanceRecords.month.requestUnlock"), exact: true });
const asScheduled = (page: Page) => page.getByRole("button", { name: t("attendanceRecords.rail.asScheduled"), exact: true });

test.beforeAll(() => loadCatalog("ko"));
test.use({ viewport: { width: 1440, height: 900 } });

test("from a question about days without a record: to the days, by the unlock filled in, back to them, one press", async ({ page }) => {
  const { row, asked } = await setup(page);
  await expect(picked(page)).toHaveCount(4);
  await expect(asScheduled(page)).toHaveCount(0);
  await unlock(page).click();
  const link = page.url();
  await expect(page.getByRole("radio", { name: reasonLabel("period_unlock", "RETRO_CORRECTION"), exact: true })).toBeChecked();
  await expectAxe(page, "unlock filled in");
  await commit(page).click();
  await expect(page).toHaveURL(/\/attendance\?/);
  expect(asked).toEqual([{ reasonCode: "RETRO_CORRECTION", relockAt: expect.stringMatching(/T00:00:00\+09:00$/) }]);
  await expect(picked(page)).toHaveCount(4);
  await expect(picked(page).locator(":focus")).toHaveCount(1);
  await expectAxe(page, "days selected");
  await fits(page, "days selected");
  await asScheduled(page).click();
  await expect(page.getByRole("status").filter({ hasText: t("attendanceRecords.fill.done", { filled: 4, unscheduled: 0, rest: 0, leave: 0, recorded: 0, locked: 0 }) })).toBeVisible();
  await expect(grid(page).getByRole("gridcell", { name: new RegExp(`^${row.name} ${FIRST}.* =`) })).toBeVisible();
  // The same link once the lock is open, however it was opened, leads straight to the days.
  await page.goto(link);
  await expect(page).toHaveURL(/\/attendance\?/);
  await expect(picked(page)).toHaveCount(4);
});

test("an unlock that waits for a second person stays on the locks and says so", async ({ page }) => {
  await setup(page, { second: true });
  await unlock(page).click();
  await commit(page).click();
  await expect(commit(page)).toHaveCount(0);
  await expect(page).toHaveURL(/\/people\/period-locks$/);
  await expect(page.getByRole("status").filter({ hasText: domainText("payroll") })).toBeVisible();
});

for (const typed of ["", "2027-03-01"]) test(`the unlock waits for a last day it can take, not for '${typed}'`, async ({ page }) => {
  const { asked } = await setup(page);
  await unlock(page).click();
  const day = page.getByRole("textbox", { name: t("periodLocks.unlock.until") });
  await expect(day).not.toHaveValue("");
  await day.fill(typed);
  await day.blur();
  await expect(day).toHaveAccessibleDescription(new RegExp(t(typed ? "uiDate.outOfRange" : "periodLocks.unlock.untilMissing")));
  await expect(commit(page)).toBeDisabled();
  await commit(page).click({ force: true });
  await expect(page).toHaveURL(/\/people\/period-locks\?/);
  expect(asked).toEqual([]);
});

test("a month closed by the workplace offers no unlock of the pay group's lock", async ({ page }) => {
  await setup(page, { closedBy: "workplace" });
  await expect(picked(page)).toHaveCount(4);
  const month = { month: fmtMonth("2026-10") };
  await expect(page.getByText(t("attendanceRecords.card.closed", month), { exact: true })).toBeVisible();
  await expect(page.getByText(t("attendanceRecords.month.closedNoLock", month))).toHaveCount(0);
  await expect(unlock(page)).toHaveCount(0);
  await expect(asScheduled(page)).toHaveCount(0);
});

test("a person who is not in the timesheet is named so after one look, not after every page", async ({ page }) => {
  const { pages } = await setup(page, { there: false });
  await expect(page.getByRole("status").filter({ hasText: t("attendanceRecords.scope.personUnavailable") })).toBeVisible();
  expect(pages()).toBe(1);
});

test("a person of whom this reader may see only some days is looked for behind the first people", async ({ page }) => {
  const { pages } = await setup(page, { there: "later" });
  await expect(picked(page)).toHaveCount(4);
  expect(pages()).toBe(2);
});
