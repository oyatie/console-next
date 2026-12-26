// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { expect as browserExpect, type Route } from "@playwright/test";
import { t } from "@console/i18n";
import { fmtMinutes, fmtMonth } from "@console/i18n/format";
import { month, serveMonthTab, type Month } from "./month-tab.browser-harness";

const tab = serveMonthTab(".cache/vite-keep-records-test");

test("a closed month counts the days that need a decision, and one press keeps the records of those selected", async () => {
  let decided = false;
  const at = "2026-12-28T12:00:00Z";
  const late = (m: string): Month => {
    const [kim, lee] = month(m, true).rows as [Month["rows"][number], Month["rows"][number]];
    const row = (r: Month["rows"][number], entry_id: string, left_out_minutes?: number) => ({
      ...r,
      month_state: { state: "CLOSED", lock_id: "00000000-0000-4000-8000-0000000000b1" } as const,
      cells: r.cells.map((c) => (c.date !== "2026-12-28" ? { ...c, plan_kind: "WORK" as const, marks: [] } : {
        ...c, plan_kind: "WORK" as const, marks: [], entry_id, entry_kind: "TIMES" as const, recognised: 420, ...(decided ? {} : { after_close: { owed: true, clocked_at: at, entry_id, left_out_minutes } }),
      })),
    });
    const summary = { scheduled_days: 23, weekday_holidays: 0, recognised_minutes: 0, outside_minutes: 0, unapproved_minutes: 0, blocking_count: 0, decision_count: 0, issue_people_count: 0, overtime_people_count: 0, after_close_people: 2, after_close_days: 2, after_close_as_scheduled_days: 5 };
    return { ...month(m, true), rows: [row(kim, "e1", 180), row(lee, "e2")], ...(decided ? {} : { summary }) };
  };
  const page = tab.page();
  const { readsOf, release } = await tab.open("", 1280, undefined, late);
  const sent: unknown[] = [];
  await page.route("**/api/v1/attendance/entries/keep", (route: Route) => {
    const body = route.request().postDataJSON() as { keep: boolean };
    decided = body.keep;
    sent.push(body);
    return route.fulfill({ json: { days: 2 } });
  });
  await browserExpect(page.getByRole("button", { name: t("attendanceClose.after.count", { people: 2, days: 2 }), exact: true })).toBeVisible();
  await browserExpect(page.getByRole("button", { name: t("attendanceClose.after.countScheduled", { days: 5 }), exact: true })).toBeVisible();
  const cell = page.getByRole("gridcell", { name: /^Kim 2026-12-28/ });
  await browserExpect(cell).toHaveText("7");
  await browserExpect(cell).toHaveAccessibleName(new RegExp(t("attendanceClose.after.owed")));
  await cell.click();
  const said = [t("attendanceClose.keep.action", { count: 2 }), t("attendanceClose.keep.leftOut", { time: fmtMinutes(180) }), t("attendanceClose.keep.unknown", { count: 1 })];
  const keep = page.getByRole("button", { name: said.join(" · ") });
  await browserExpect(page.getByRole("button", { name: [t("attendanceClose.keep.action", { count: 1 }), said[1]].join(" · "), exact: true })).toBeVisible();
  await page.keyboard.press("Shift+ArrowDown");
  await keep.click();
  await browserExpect.poll(() => readsOf("2026-12")).toBe(2);
  release();
  const receipt = page.getByRole("status").filter({ hasText: t("attendanceClose.keep.done", { count: 2 }) });
  await browserExpect(receipt).toBeVisible();
  await browserExpect(cell).not.toHaveAccessibleName(new RegExp(t("attendanceClose.after.owed")));
  await receipt.getByRole("button", { name: t("uiReceipt.undoApplied") }).click();
  await browserExpect.poll(() => readsOf("2026-12")).toBe(3);
  release();
  await browserExpect(keep).toBeVisible();
  const days = [{ entry_id: "e1", clocked_at: at }, { entry_id: "e2", clocked_at: at }];
  expect(sent).toEqual([{ keep: true, days }, { keep: false, days }]);
});

test("the counts of an open month under a payroll lock lead to their days, over everybody and not the pages loaded", async () => {
  const at = "2026-12-28T12:00:00Z";
  const summary = { scheduled_days: 23, weekday_holidays: 0, recognised_minutes: 0, outside_minutes: 0, unapproved_minutes: 0, blocking_count: 0, decision_count: 0, issue_people_count: 0, overtime_people_count: 0, after_close_people: 1, after_close_days: 14, after_close_as_scheduled_days: 1, after_close_as_scheduled_minutes: 23, after_close_payroll_lock: { whole_month: false, pay_groups: ["Office"] } };
  const page = tab.page();
  await tab.open("", 1280, undefined, (m) => ({ ...month(m, true), people_total: 102, summary }));
  // A third person, on a page of the month not loaded, has the days counted.
  const asked: (string | null)[] = [];
  await page.route("**/api/v1/attendance/month?*after_close=*", (route: Route) => {
    const filter = new URL(route.request().url()).searchParams.get("after_close");
    asked.push(filter);
    const [kim] = month("2026-12", true).rows as [Month["rows"][number]];
    const days = filter === "owed" ? 14 : 1;
    const choi = { ...kim, employee_id: "00000000-0000-4000-8000-000000000003", employee_number: "E-000103", name: "Choi", cells: kim.cells.map((c, i) => (i >= days ? c : { ...c, plan_kind: "WORK" as const, after_close: { owed: filter === "owed", clocked_at: at, ...(filter === "owed" ? { short_minutes: 300 } : { left_out_minutes: 23 }) } })) };
    return route.fulfill({ json: { month: "2026-12", people_total: 1, rows: [choi], summary, next_cursor: null } });
  });
  const payroll = page.getByText(t("attendanceClose.after.payrollLockedGroups", { month: fmtMonth("2026-12"), groups: "Office" }));
  await browserExpect(payroll).toBeVisible();
  await browserExpect(payroll).toContainText(t("attendanceClose.after.unpaid", { time: fmtMinutes(23) }));
  // The company sets once from here how many minutes past the end are asked about.
  await browserExpect(page.getByRole("link", { name: t("attendanceClose.after.notice"), exact: true })).toHaveAttribute("href", /\/settings\?section=operations$/);
  const list = (key: "owed" | "scheduled") => page.getByRole("grid", { name: t(`attendanceClose.after.${key}`), exact: true }).getByRole("row", { name: /Choi/ });
  await page.getByRole("button", { name: t("attendanceClose.after.count", { people: 1, days: 14 }), exact: true }).click();
  await browserExpect(list("owed")).toHaveCount(12);
  await browserExpect(list("owed").first()).toContainText(t("attendanceClose.after.short", { time: fmtMinutes(300) }));
  await page.getByRole("button", { name: t("attendance.monthConsole.bottom.more", { count: 2 }), exact: true }).click();
  await browserExpect(list("owed")).toHaveCount(14);
  await browserExpect(page.getByRole("gridcell", { name: /^Kim 2026-12-01/ })).toHaveCount(0);
  await page.getByRole("button", { name: t("attendanceClose.after.countScheduled", { days: 1 }), exact: true }).click();
  await browserExpect(list("scheduled")).toHaveCount(1);
  await browserExpect(list("scheduled")).toContainText(t("attendanceClose.after.outside", { time: fmtMinutes(23) }));
  await page.getByRole("button", { name: t("home.inbox.filter.all"), exact: true }).click();
  await browserExpect(page.getByRole("gridcell", { name: /^Kim 2026-12-01/ })).toBeVisible();
  expect(asked).toEqual(["owed", "as_scheduled"]);
});
