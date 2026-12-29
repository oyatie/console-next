// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as browserExpect, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import type { components } from "@console/api/schema";
import { startFixtureServer } from "../../../lib/browser-test";

const [fixtureUrl] = Object.values(import.meta.glob<string>("./month-tab.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let harness: Awaited<ReturnType<typeof startFixtureServer>>;
beforeAll(async () => {
  await loadCatalog("ko");
  harness = await startFixtureServer("month-days");
}, 60_000);
afterAll(async () => { await harness?.close(); });

type Row = components["schemas"]["AttendanceMonthGrid"]["rows"][number];
type Sent = { employee_id: string; work_date: string; base_entry_id: string | null; value: string };
const dates = Array.from({ length: 31 }, (_, i) => i + 1);
const entry = (n: number, date: string) => `00000000-0000-4000-8000-00000${n}0000${date.slice(8)}`;
/** A person on the sheet from one day to another: the read carries only those days, each worked as many minutes over 400 as its date. */
const person = (month: string, n: number, name: string, number: string, from: number, to: number): Row => ({
  employee_id: `00000000-0000-4000-8000-00000000000${n}`, employee_number: number, name, own: false, month_state: { state: "OPEN" },
  cells: dates.filter((d) => d >= from && d <= to).map((d) => `${month}-${String(d).padStart(2, "0")}`)
    .map((date) => ({ date, plan_kind: "WORK", entry_id: entry(n, date), entry_kind: "TIMES", recognised: 400 + Number(date.slice(8)), unrecognised: 0, not_worked: 0 })),
  totals: { recognised: 0, approved: 0, unrecognised: 0, not_worked: 0, blocking: 0, decision: 0 },
});

test("a person hired or gone in the middle of the month keeps each day under its own date, typed or pasted", async () => {
  const { page, url } = harness;
  let sent: Sent[] = [];
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/access/me", (route) => route.fulfill({ json: { is_ops: true, entries: [] } }));
  await page.route("**/api/v1/attendance/month?*", (route: Route) => {
    const month = new URL(route.request().url()).searchParams.get("month")!;
    return route.fulfill({ json: { month, people_total: 2, work_pattern_summary: null, next_cursor: null, rows: [person(month, 1, "Kim", "E-000001", 10, 31), person(month, 2, "Lee", "GN-0101", 1, 20)] } });
  });
  await page.route("**/api/v1/attendance/entries/preview", (route: Route) => {
    sent = (route.request().postDataJSON() as { cells: Sent[] }).cells;
    const none = { blocking: 0, decision: 0, info: 0 };
    return route.fulfill({ json: { cells: sent.map(({ employee_id, work_date }) => ({ employee_id, work_date, status: "OK" })), ok: sent.length, unchanged: 0, refused: 0, conflicts: 0, closes: none, opens: none } });
  });
  await page.route("**/month-days-test*", (route) => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><div id="root"></div><script type="module" src="${fixtureUrl}"></script></html>` }));
  await page.goto(`${url}month-days-test?arrival=clean&look=console`);
  const grid = page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
  const day = (name: string, d: number) => grid.getByRole("gridcell", { name: new RegExp(`^${name} 2026-12-${String(d).padStart(2, "0")}`) });

  for (const [name, d] of [["Kim", 10], ["Kim", 31], ["Lee", 1], ["Lee", 20]] as const) await browserExpect(day(name, d)).toHaveAccessibleName(new RegExp(`6:${40 + d}|7:${String(d - 20).padStart(2, "0")}`));
  for (const [name, d] of [["Kim", 1], ["Kim", 9], ["Lee", 21]] as const) await browserExpect(day(name, d)).not.toHaveAccessibleName(/ \d:\d\d/);

  // A whole month for both, with a time on every day: the days either was not on the sheet are left out and counted.
  const value = (d: number) => `8-${17 + (d % 3)}`;
  await day("Kim", 1).click();
  await page.evaluate((copied) => {
    const e = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(e, "clipboardData", { value: { getData: (type: string) => (type === "text/plain" ? copied : "") } });
    document.activeElement?.dispatchEvent(e);
  }, [[t("attendanceRecords.grid.number"), ...dates], ...["GN-0101", "E-000001"].map((number) => [number, ...dates.map(value)])].map((row) => row.join("\t")).join("\n"));
  await page.getByRole("button", { name: t("attendanceRecords.paste.preview.accept", { cells: 42 }), exact: true }).click();
  await browserExpect(day("Kim", 10)).toHaveAccessibleName(new RegExp(value(10)));
  for (const [name, d] of [["Kim", 9], ["Lee", 21]] as const) await browserExpect(day(name, d)).not.toHaveAccessibleName(/8-1\d/);

  // Nor is a time typed there kept, where it would block the save of the rest.
  await day("Lee", 25).click();
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await browserExpect(page.getByRole("status").filter({ hasText: t("attendanceSchedule.notOnSheet", { date: "2026-12-25" }) })).toBeVisible();
  await browserExpect(day("Lee", 25)).not.toHaveAccessibleName(/9-18/);

  await grid.focus();
  await page.keyboard.press("ControlOrMeta+s");
  await browserExpect.poll(() => sent.length).toBe(42);
  for (const cell of sent) expect(cell).toMatchObject({ base_entry_id: entry(cell.employee_id.endsWith("1") ? 1 : 2, cell.work_date), value: value(Number(cell.work_date.slice(8))) });
});
