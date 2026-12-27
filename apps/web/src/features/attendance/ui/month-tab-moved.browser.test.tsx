// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { expect as browserExpect, type Page } from "@playwright/test";
import { t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { dayPaneHead } from "../present";
import { person, serveMonthTab, type Month } from "./month-tab.browser-harness";

const tab = serveMonthTab(".cache/vite-month-tab-moved-test");
let page: Page;
beforeAll(() => { page = tab.page(); });

// Lee left a workplace whose December is closed for an open one on Wednesday the 16th: the row has the month's strictest
// state, and the days since name their own, as the server judges a save.
const CLOSED = { state: "CLOSED" as const, lock_id: null, no_period_lock: true };
const OPEN = { state: "OPEN" as const };
const whole = person("2026-12", 2, "Lee", "GN-0101", true);
// In the open workplace all month.
const choi = person("2026-12", 3, "Choi", "GN-0102", true);
const lee = { ...whole, month_state: CLOSED, cells: whole.cells.map((c) => ({ ...c, marks: c.plan_kind === "WORK" ? ["NO_RECORD" as const] : [], ...(c.date < "2026-12-16" ? {} : { month_state: OPEN }) })) };

const grid = () => page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
/** What has the grid's keys: the input its active square keeps ready. */
const keys = () => grid().locator("[data-focus] input");
const day = (date: string, name = "Lee") => grid().getByRole("gridcell", { name: new RegExp(`^${name} ${date}`) });
const drafted = (value: string) => new RegExp(` ${t("attendanceRecords.grid.draftOf", { value })}`);
const drafts = () => grid().getByRole("gridcell", { name: new RegExp(` ${t("attendanceRecords.grid.draftOf", { value: "" })}`) });
const closedMonth = () => page.getByText(t("attendanceRecords.month.closedNoLock", { month: fmtMonth("2026-12") }));
const asScheduled = () => page.getByRole("button", { name: t("attendanceRecords.rail.asScheduled"), exact: true });

async function open(from: string, to: string, rows: Month["rows"] = [lee]) {
  await page.clock.setFixedTime(new Date("2026-12-30T09:00:00+09:00"));
  await tab.open(`arrival=clean&row=${lee.employee_id}&from=${from}&to=${to}`, 1280, undefined, (month) => ({ month, people_total: rows.length, work_pattern_summary: "Office 09-18", rows }));
  await browserExpect(keys()).toBeFocused();
}

test("a day since the move takes what is typed, a day before it is refused with the reason", async () => {
  await open("2026-12-15", "2026-12-15");
  await browserExpect(closedMonth()).toBeVisible();
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await browserExpect(page.getByRole("status").filter({ hasText: t("attendanceRecords.card.closed", { month: fmtMonth("2026-12") }) })).toBeVisible();
  await browserExpect(drafts()).toHaveCount(0);
  await day("2026-12-16").click();
  // Said of the days selected: these take writes.
  await browserExpect(closedMonth()).toHaveCount(0);
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await browserExpect(day("2026-12-16")).toHaveAccessibleName(drafted("9-18"));
});

test("recording as scheduled and pasting fill the days since the move and leave the ones before it", async () => {
  await open("2026-12-14", "2026-12-17");
  await asScheduled().click();
  await browserExpect(day("2026-12-17")).toHaveAccessibleName(drafted("="));
  await browserExpect(drafts()).toHaveCount(2);
  await day("2026-12-15").click();
  await browserExpect(asScheduled()).toHaveCount(0);
  await page.evaluate(() => {
    const e = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(e, "clipboardData", { value: { getData: (type: string) => (type === "text/plain" ? "8-17\t8-17" : "") } });
    document.activeElement?.dispatchEvent(e);
  });
  await page.getByRole("button", { name: t("attendanceRecords.paste.preview.accept", { cells: 1 }), exact: true }).click();
  await browserExpect(day("2026-12-16")).toHaveAccessibleName(drafted("8-17"));
  await browserExpect(drafts()).toHaveCount(2);
});

test("a day since the move is entered from its pane as any open day: in the grid", async () => {
  const date = "2026-12-17";
  await open("2026-12-15", "2026-12-15");
  await page.route("**/api/v1/attendance/people/*/month?*", (route) => route.fulfill({ json: {
    name: "Lee", history: [], month_state: CLOSED,
    days: [{ date, plan: { kind: "WORK" }, marks: ["NO_RECORD"], recognition: { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 }, month_state: OPEN }],
  } }));
  await day(date).click();
  await page.keyboard.press("p");
  const enter = page.getByRole("button", { name: t("attendanceRecords.day.rewrite"), exact: true });
  await enter.click();
  await browserExpect(enter).toHaveCount(0);
  await browserExpect(page.getByRole("heading", { name: dayPaneHead("record", date).title })).toHaveCount(0);
  await day(date).dblclick();
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await browserExpect(day(date)).toHaveAccessibleName(drafted("9-18"));
  expect(await drafts().count()).toBe(1);
});

const shut = () => page.getByRole("status").filter({ hasText: t("attendanceRecords.card.closed", { month: fmtMonth("2026-12") }) });
const select = async (from: ReturnType<typeof day>, to: ReturnType<typeof day>) => { await from.click(); await to.click({ modifiers: ["Shift"] }); };

test("one value into a selection over the move, and filling down, reach only the days since", async () => {
  await open("2026-12-17", "2026-12-17", [choi, lee]);
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await select(day("2026-12-14"), day("2026-12-17"));
  await page.keyboard.press("ControlOrMeta+Enter");
  await browserExpect(day("2026-12-16")).toHaveAccessibleName(drafted("9-18"));
  await browserExpect(drafts()).toHaveCount(2);
  await day("2026-12-15", "Choi").click();
  for (const next of ["Tab", "Enter"]) {
    await page.keyboard.type("8-17");
    await page.keyboard.press(next);
  }
  await select(day("2026-12-15", "Choi"), day("2026-12-16"));
  await page.keyboard.press("ControlOrMeta+d");
  await browserExpect(day("2026-12-16")).toHaveAccessibleName(drafted("8-17"));
  // Choi's two, and Lee's of the 16th and 17th.
  await browserExpect(drafts()).toHaveCount(4);
});

test("a day before the move looks locked, and Delete on what is saved there says why", async () => {
  const saved = { ...lee, cells: lee.cells.map((c) => ["2026-12-15", "2026-12-16"].includes(c.date) ? { ...c, entry_id: `00000000-0000-4000-8000-0000000001${c.date.slice(8)}` } : c) };
  await open("2026-12-15", "2026-12-15", [saved]);
  await browserExpect(day("2026-12-15")).toHaveAttribute("data-look", "locked");
  await browserExpect(day("2026-12-16")).not.toHaveAttribute("data-look", "locked");
  await page.keyboard.press("Delete");
  await browserExpect(shut()).toBeVisible();
  await day("2026-12-16").click();
  await page.keyboard.press("Delete");
  await browserExpect(page.getByRole("heading", { name: dayPaneHead("view", "2026-12-16").title })).toBeVisible();
  await browserExpect(shut()).toHaveCount(0);
});

test("a month is closed above the grid only while no day shown takes writes", async () => {
  await open("2026-12-15", "2026-12-15", [choi, lee]);
  // Said of the linked person's day, the only one selected.
  await browserExpect(closedMonth()).toBeVisible();
  await browserExpect(page.getByText(t("attendance.monthConsole.closeStatus.partly"), { exact: true })).toBeVisible();
  await day("2026-12-15", "Choi").click();
  await browserExpect(closedMonth()).toHaveCount(0);
  // Under a period unlock the days beside the closed ones are provisional: the month says both.
  await open("2026-12-15", "2026-12-15", [{ ...choi, month_state: { state: "REOPENED", lock_id: "lock" } }, lee]);
  await browserExpect(page.getByText(t("attendance.monthConsole.closeStatus.partlyReopened"), { exact: true })).toBeVisible();
});

test("a day after somebody left is no closed day", async () => {
  await open("2026-12-24", "2026-12-26", [{ ...lee, cells: lee.cells.filter((c) => c.date <= "2026-12-25") }]);
  await browserExpect(closedMonth()).toHaveCount(0);
  await day("2026-12-26").click();
  await browserExpect(day("2026-12-26")).toHaveAttribute("aria-selected", "true");
  await browserExpect(closedMonth()).toHaveCount(0);
  await day("2026-12-15").click();
  await browserExpect(closedMonth()).toBeVisible();
});
