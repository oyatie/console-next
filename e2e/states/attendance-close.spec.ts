// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import type { components } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../../apps/web/src/ui/composer/actions";
import { expectAxe, fits } from "../a11y";
import { attendanceReads } from "../mock/attendance";
import { AT, id, screenAccess } from "../mock/fixtures";
import { mockRoute } from "../mock/route";
import { mockScreen } from "../mock/screen";
import { screens } from "./registry";
import { attendanceScreens, type AttendanceState } from "./attendance";
import { attendanceReadState } from "./attendance-helpers";

test.beforeAll(() => loadCatalog("ko"));
const screen = attendanceScreens.find(candidate => candidate.key === "attendance-close")!;
// The unit control: Classic's select is named by its label; Console's select button names its value, then the label.
const scope = (page: Page) => page.getByRole("combobox", { name: t("attendanceRecords.scope.label") })
  .or(page.getByRole("button", { name: t("attendanceRecords.scope.label") }));

for (const state of Object.keys(screen.states) as AttendanceState[]) for (const width of [1440, 390]) {
  test(`${screen.key}: ${state} at ${width}px @ui-state`, async ({ page }) => {
    await attendanceReadState(page, screen, state, width);
  });
}

const closed: components["schemas"]["AttendanceMonthClose"] = {
  id: id(800), month: "2026-10-01", branch_scope: "org", attested_by: id(1), attested_at: AT,
  closed_at: AT, period_lock_id: id(801), amendments: [], checks: [
    { key: "open_exceptions", ok: true, note: "0" },
    { key: "pending_leave", ok: true, warn: true, note: "2" },
    { key: "not_already_closed", ok: true },
  ],
};
const handoffs: { name: string; wp?: string; row: components["schemas"]["AttendanceMonthCloseItem"] }[] = [
  { name: "organization closed", row: { branch_scope: "org", closed: true, open_exceptions: 0, pending_leave: 2, close: closed } },
  { name: "organization open", row: { branch_scope: "org", closed: false, open_exceptions: 7, pending_leave: 2 } },
  { name: "workplace closed", wp: id(5), row: { branch_scope: id(5), closed: true, open_exceptions: 0, pending_leave: 0,
    close: { ...closed, branch_scope: id(5), period_lock_id: undefined, checks: closed.checks.map(check => check.key === "pending_leave" ? { ...check, warn: false, note: "0" } : check) } } },
];
for (const { name, wp, row } of handoffs) for (const width of [1440, 390]) for (const theme of ["light", "dark"]) {
  test(`month close ${name} handoff at ${width}px in ${theme} @ui-state`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.addInitScript(value => localStorage.setItem("console.theme", value), theme);
    const fixture = { ...await mockScreen(page, screens[0], "populated"), ...await attendanceReads(page, screen, "populated") };
    await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { ...screenAccess("/attendance"), entries: ["/attendance", "/people/period-locks"].flatMap(path => screenAccess(path).entries) } });
    await mockRoute(page, "get", "/api/v1/attendance/closes", { status: 200, json: { month: "2026-10", items: [row] } });
    if (wp) await mockRoute(page, "get", "/api/v1/attendance/schedule/tree", { status: 200, json: {
      date: "2026-10-04", people_total: 4, people_unscheduled: 0, holidays_loaded: true,
      nodes: [{ id: wp, kind: "WORKPLACE", name: "부산사업장", people: 4, unscheduled: 0 }],
    } });
    await page.goto(`/attendance?tab=close&month=2026-10${wp ? `&wp=${wp}` : ""}`);
    const table = page.getByRole("grid", { name: t("attendance.tab.close"), exact: true });
    await expect(table.getByText(wp ? "부산사업장" : t("attendanceRecords.scope.allUnknown"), { exact: true })).toBeVisible();
    await expect(table.getByText(t("attendance.close.pendingLeave"), { exact: true }).first()).toBeVisible();
    await expect(table.getByText(t(row.closed ? "attendance.close.frozenCount" : "attendance.count", { count: row.pending_leave }), { exact: true }).first()).toBeVisible();
    await expect(table.getByText(t(row.closed ? "attendance.close.closed" : "attendance.close.open"), { exact: true })).toBeVisible();
    const unlock = table.getByRole("link", { name: t("attendanceRecords.month.requestUnlock"), exact: true });
    await expect(unlock).toHaveCount(row.close?.period_lock_id ? 1 : 0);
    if (row.close?.period_lock_id) await expect(unlock).toHaveAttribute("href", `/people/period-locks?unlock=${row.close.period_lock_id}`);
    if (row.close) {
      await expect(table.locator("time")).toHaveAttribute("datetime", row.close.closed_at);
      await expect(table.locator("time")).not.toHaveText(/^[—–]$/);
    } else await expect(table.locator("time")).toHaveCount(0);
    if (width === 1440) await expect(table.getByRole("columnheader", { name: "기간 잠금", exact: true })).toHaveCount(row.close?.period_lock_id ? 1 : 0);
    if (row.closed) await expect(table.getByText(t("attendance.close.frozenCount", { count: row.open_exceptions }), { exact: true }).first()).toBeVisible();
    else await expect(table.getByText(/마감 시점/)).toHaveCount(0);
    await expect(scope(page)).not.toContainText(t("attendanceRecords.scope.unavailable"));
    if (!wp) {
      await expect(table.getByText(t("attendanceRecords.scope.all", { count: 2 }), { exact: true })).toHaveCount(0);
      await expect(scope(page)).toContainText(t("attendanceRecords.scope.all", { count: 1 }));
    }
    await expect(table.getByText(t("attendanceRecords.month.locks"), { exact: true })).toHaveCount(0);
    await expect(table.getByRole("button")).toHaveCount(0);
    await fits(page, `month-close/${name}/${width}/${theme}`);
    await expectAxe(page, `month-close/${name}/${width}/${theme}`);
    await page.screenshot({ path: test.info().outputPath("handoff.png"), fullPage: true });
    expect(fixture.forbidden).toEqual([]);
    expect(fixture.unexpected).toEqual([]);
    fixture.release();
  });
}

for (const width of [1440, 390]) for (const scope of ["all", "unavailable"] as const) {
  test(`month close ${scope} workplace label at ${width}px @ui-state`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    const fixture = { ...await mockScreen(page, screens[0], "populated"), ...await attendanceReads(page, screen, "populated") };
    const path = new URL(screen.path, "http://localhost");
    if (scope === "all") path.searchParams.delete("wp");
    else {
      path.searchParams.set("wp", id(6));
      await mockRoute(page, "get", "/api/v1/attendance/closes", { status: 200, json: {
        month: "2026-10", items: [{ branch_scope: id(6), closed: false, open_exceptions: 0, pending_leave: 0 }],
      } });
    }
    await page.goto(path.pathname + path.search);
    const table = page.getByRole("grid", { name: t("attendance.tab.close"), exact: true });
    await expect(table.getByText(t(scope === "all" ? "attendanceRecords.scope.allUnknown" : "attendanceRecords.scope.unavailable"), { exact: true })).toBeVisible();
    if (scope === "all") {
      await expect(table.getByText(t("attendance.close.unavailable"), { exact: true })).toHaveCount(0);
      expect(fixture.requests.filter(request => request.path === screen.read).map(request => request.query.branch_id)).toEqual([undefined]);
    }
    if (scope === "all") {
      await expect(table.getByText(t("attendance.close.open"), { exact: true })).toBeVisible();
      await expect(table.getByText(t("attendance.count", { count: 7 }), { exact: true }).first()).toBeVisible();
    } else {
      expect(fixture.requests.filter(request => request.path === screen.read)).toEqual([]);
      await expect(page.getByRole("button", { name: t("attendance.close.confirmButton") })).toHaveCount(0);
    }
    await fits(page, `month-close/${scope}/${width}`);
    await expectAxe(page, `month-close/${scope}/${width}`);
    expect(fixture.forbidden).toEqual([]);
    expect(fixture.unexpected).toEqual([]);
  });
}

for (const width of [1440, 1280, 390]) for (const theme of ["light", "dark"]) {
  test(`workplace selection, preflight and receipt agree at ${width}px in ${theme} @ui-state`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 });
    await page.addInitScript(value => localStorage.setItem("console.theme", value), theme);
    const fixture = { ...await mockScreen(page, screens[0], "populated"), ...await attendanceReads(page, screen, "populated") };
    const month = "2026-10", wp = id(42), branch = id(5);
    await mockRoute(page, "get", "/api/v1/attendance/schedule/tree", { status: 200, json: {
      date: "2026-10-04", people_total: 4, people_unscheduled: 0, holidays_loaded: true,
      nodes: [{ id: wp, branch_id: branch, kind: "WORKPLACE", name: "Jeju Office", people: 4, unscheduled: 0 }],
    } });
    const sent: unknown[] = [];
    await mockRoute(page, "post", "/api/v1/attendance/closes/preflight", request => {
      sent.push(request.postDataJSON());
      return { status: 200, json: { month: month + "-01", branch_scope: branch, checks: [], can_close: true } };
    });
    await mockRoute(page, "post", "/api/v1/attendance/closes", request => {
      sent.push(request.postDataJSON());
      return { status: 201, json: { ...closed, branch_scope: branch } };
    });
    await page.goto("/attendance?tab=close&month=" + month);
    await scope(page).click();
    await page.getByRole("option", { name: /Jeju Office/ }).click();
    await expect(page).toHaveURL(url => url.searchParams.get("wp") === wp);
    const grid = page.getByRole("grid", { name: t("attendance.tab.close") });
    await grid.getByText("Jeju Office", { exact: true }).click();
    expect(fixture.requests.filter(r => r.path === screen.read).at(-1)?.query.branch_id).toBe(branch);
    await page.getByRole("button", { name: t("attendance.close.confirmButton"), exact: true }).click();
    const sheet = page.getByRole("dialog", { name: t("attendance.close.confirmButton") });
    await expect(sheet).toContainText(month + " · Jeju Office");
    await sheet.getByRole("checkbox").locator("xpath=ancestor::label[1]").click();
    await sheet.getByRole("button", { name: commitLabel({ kind: "attendanceClose", mode: "complete" }), exact: true }).click();
    await expect(sheet).toBeHidden();
    expect(sent).toEqual([{ month, branch_scope: branch }, { month, branch_scope: branch, attest: true }]);
    expect(fixture.unexpected).toEqual([]);
  });
}
