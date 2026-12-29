// SPDX-License-Identifier: LicenseRef-Proprietary
// What a person who works down the month table meets: the refused square, the day's panel, the month kept, the exceptions, the look.
import { beforeAll, expect, test } from "vitest";
import { expect as browserExpect, type Page } from "@playwright/test";
import { t } from "@console/i18n";
import { person, serveMonthTab, type Month } from "./month-tab.browser-harness";

const tab = serveMonthTab(".cache/vite-month-tab-ways-test");
let page: Page;
beforeAll(() => { page = tab.page(); });

const month = (m: string, rows: Month["rows"]): Month => ({ month: m, people_total: rows.length, work_pattern_summary: "Office 09-18", rows });
const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const staff = (m: string, count: number, cell: (n: number, c: Month["rows"][number]["cells"][number]) => object = () => ({})) =>
  month(m, Array.from({ length: count }, (_, i) => {
    const p = person(m, 1, i ? `Lee ${i}` : "Kim", `E-${String(i + 1).padStart(6, "0")}`, true);
    return { ...p, employee_id: id(i + 1), cells: p.cells.map((c) => ({ ...c, ...cell(i, c) })) };
  }));
const grid = () => page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
const day = (name: string, date: string) => grid().getByRole("gridcell", { name: new RegExp(`^${name} ${date}`) });
const editor = () => grid().locator("[data-editing] input");
const pane = () => page.locator('[data-pane="record"]');
const refused = (value: string) => page.getByText(t("attendanceRecords.status.refused", { value })).filter({ visible: true });
const issues = () => page.getByRole("grid", { name: t("attendance.monthConsole.bottom.issuesTitle"), exact: true });
const open = async (read: (m: string) => Month, width = 1440, platform = "MacIntel") => {
  const reads = await tab.open(`arrival=clean&platform=${platform}`, width, undefined, read);
  await page.setViewportSize({ width, height: 900 });
  await browserExpect(day("Kim", "2026-12-01")).toBeVisible();
  return reads;
};

test.each([["Enter", "Lee 1", "2026-12-01"], ["Tab", "Kim", "2026-12-02"]])("a value the save would refuse keeps its square on %s and says why, so what is typed blind lands on nobody else", async (key, next, date) => {
  await open((m) => staff(m, 3));
  await day("Kim", "2026-12-01").click();
  await page.keyboard.type("9-18+2");
  await page.keyboard.press(key);
  await browserExpect(refused("9-18+2")).toBeVisible();
  await browserExpect(editor()).toBeFocused();
  await page.keyboard.type("0");
  await page.keyboard.press(key);
  await browserExpect(refused("9-18+20")).toBeVisible();
  await browserExpect(editor()).toHaveAccessibleName(/^Kim 2026-12-01/);
  await browserExpect(day(next, date)).not.toHaveAccessibleName(new RegExp(t("attendanceRecords.grid.draftOf", { value: "" }).trim()));
  // Put right, the key goes on.
  await editor().fill("9-18");
  await page.keyboard.press(key);
  await browserExpect(day(next, date)).toHaveAttribute("data-focus", "true");
  await browserExpect(refused("9-18+20")).toHaveCount(0);
});

test("the likely value offered for a refused one is taken with a press, and the keys are the table's again", async () => {
  await open((m) => staff(m, 3));
  await day("Kim", "2026-12-01").click();
  await page.keyboard.type("7:48-5:10");
  await page.keyboard.press("Enter");
  await page.getByRole("button", { name: t("attendanceRecords.fix.use", { value: "7:48-17:10" }), exact: true }).click();
  await browserExpect(day("Kim", "2026-12-01")).toHaveAccessibleName(new RegExp(t("attendanceRecords.grid.draftOf", { value: "7:48-17:10" })));
  await page.keyboard.press("ArrowDown");
  await browserExpect(day("Lee 1", "2026-12-01")).toHaveAttribute("data-focus", "true");
});

test.each([["Win32", "Control", "Ctrl+S"], ["MacIntel", "Meta", "⌘S"]])("on %s the table's chords act on the selection while its input waits for a letter", async (platform, mod, cap) => {
  await open((m) => staff(m, 4), 1440, platform);
  const drafted = (value: string) => grid().getByRole("gridcell", { name: new RegExp(`${t("attendanceRecords.grid.draftOf", { value })}\\s*$`) });
  await day("Kim", "2026-12-01").click();
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await browserExpect(page.getByRole("button", { name: t("attendanceRecords.toolbar.save") })).toContainText(cap);
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press(`${mod}+d`);
  await browserExpect(drafted("9-18")).toHaveCount(3);
  await page.keyboard.press(`${mod}+z`);
  await browserExpect(drafted("9-18")).toHaveCount(1);
  await page.keyboard.press(`${mod}+Shift+z`);
  await browserExpect(drafted("9-18")).toHaveCount(3);
  await page.keyboard.press("Delete");
  await browserExpect(drafted("9-18")).toHaveCount(0);
  await day("Lee 1", "2026-12-02").click();
  await page.keyboard.type("8-17");
  await page.keyboard.press("Enter");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Shift+ArrowUp");
  await page.keyboard.press("Shift+ArrowUp");
  await page.keyboard.press(`${mod}+Enter`);
  await browserExpect(drafted("8-17")).toHaveCount(3);
  // The save takes along what stands in the open square.
  await day("Kim", "2026-12-03").click();
  await page.keyboard.type("7-16");
  await page.keyboard.press(`${mod}+s`);
  await browserExpect(pane()).toContainText(t("attendanceRecords.save.title", { count: 4 }));
  await browserExpect(drafted("7-16")).toHaveCount(1);
});

test("a saved square opens with what is saved, and Enter without a change writes nothing", async () => {
  const saved = { entry_id: "00000000-0000-4000-8000-0000000000e1", entry_kind: "TIMES", segments: [{ start: 540, end: 1080 }], recognised: 480 };
  await open((m) => staff(m, 3, (_, c) => (c.date === "2026-12-01" ? saved : {})));
  const draft = new RegExp(t("attendanceRecords.grid.draftOf", { value: "" }).trim());
  await day("Kim", "2026-12-01").dblclick();
  await browserExpect(editor()).toHaveValue("09:00-18:00");
  // As wide as its text, so that the days beyond it can be pressed.
  const { width } = (await editor().boundingBox())!;
  expect([width > 60, width < 120]).toEqual([true, true]);
  await page.keyboard.press("Enter");
  await browserExpect(day("Lee 1", "2026-12-01")).toHaveAttribute("data-focus", "true");
  await browserExpect(day("Kim", "2026-12-01")).not.toHaveAccessibleName(draft);
  // One part changed keeps the rest.
  await page.keyboard.press("F2");
  await page.keyboard.press("Backspace");
  await page.keyboard.type("5");
  await page.keyboard.press("Enter");
  await browserExpect(day("Lee 1", "2026-12-01")).toHaveAccessibleName(new RegExp(t("attendanceRecords.grid.draftOf", { value: "09:00-18:05" })));
  // Typed on, it is replaced; emptied, it asks before the day is taken back.
  await page.keyboard.type("9");
  await browserExpect(editor()).toHaveValue("9");
  await editor().fill("");
  await page.keyboard.press("Enter");
  await browserExpect(pane()).toBeVisible();
  await browserExpect(day("Lee 2", "2026-12-01")).toHaveAttribute("data-focus", "true");
  await browserExpect(day("Lee 2", "2026-12-01")).not.toHaveAccessibleName(draft);
});

test("the bar opens the chosen square's day, and its open panel follows the selection until a form in it is begun", async () => {
  const kim = { ...staff("2026-12", 1).rows[0]! };
  const entry = { id: "00000000-0000-4000-8000-0000000000e1", batch_id: "b", kind: "TIMES", segments: [{ start: 540, end: 1080 }], source: "MANUAL", evidence_kind: "PAPER_SHEET", undone: false, created_at: "2026-12-06T12:00:00Z", created_by_name: "Clerk" };
  await open((m) => staff(m, 3));
  await page.route("**/api/v1/attendance/people/*/month?*", (route) => route.fulfill({ json: {
    employee_id: kim.employee_id, name: "Kim", month: "2026-12", history: [], month_state: { state: "OPEN" }, provisional: false, totals: kim.totals,
    days: ["2026-12-01", "2026-12-02", "2026-12-03"].map((date) => ({ date, plan: { kind: "WORK", holiday_work: false }, marks: [], entry, recognition: { recognised: 480, regular: 480, outside: 0, excess_open: 0, late: 0, early: 0, away: 0, not_worked: 0, buckets: [] }, month_state: { state: "OPEN" } })),
  } }));
  const way = page.getByRole("button", { name: t("attendanceRecords.toolbar.day"), exact: true });
  await browserExpect(way).toHaveCount(0);
  await day("Kim", "2026-12-01").click();
  await way.click();
  await browserExpect(pane()).toContainText("Kim");
  await day("Lee 1", "2026-12-02").click();
  await browserExpect(pane()).toContainText("Lee 1");
  const title = await pane().getByRole("heading").first().textContent();
  await page.keyboard.press("ArrowRight");
  await browserExpect(pane().getByRole("heading").first()).not.toHaveText(title!);
  // The keys stay with the table, and Escape there closes the panel.
  await browserExpect(day("Lee 1", "2026-12-03").locator("input")).toBeFocused();
  await pane().getByRole("button", { name: t("attendanceRecords.day.correct"), exact: true }).click();
  await browserExpect(pane()).toContainText(t("attendanceRecords.correct.title"));
  await day("Kim", "2026-12-01").click();
  await browserExpect(pane()).toContainText(t("attendanceRecords.correct.title"));
  await browserExpect(pane()).toContainText("Lee 1");
});

test("the menu and the overtime tab keep the month last opened", async () => {
  await page.clock.setFixedTime(new Date("2026-12-16T09:00:00+09:00"));
  const weeks: string[] = [];
  await open((m) => staff(m, 2));
  page.on("request", (r) => { if (r.url().includes("/attendance/week52")) weeks.push(new URL(r.url()).searchParams.get("week_start")!); });
  const menu = () => page.evaluate(() => (window as unknown as { openMenu: () => Promise<void> }).openMenu());
  const overtime = () => page.getByRole("link", { name: t("attendance.tab.overtime"), exact: true }).click();
  await page.getByRole("button", { name: t("attendanceRecords.toolbar.prevMonth"), exact: true }).click();
  await browserExpect(day("Kim", "2026-11-02")).toBeVisible();
  await menu();
  await browserExpect(day("Kim", "2026-11-02")).toBeVisible();
  // The last week that lies whole in November, not the one that begins on its 30th.
  await overtime();
  await browserExpect.poll(() => weeks.at(-1)).toBe("2026-11-23");
  await menu();
  await page.getByRole("button", { name: t("attendanceRecords.toolbar.nextMonth"), exact: true }).click();
  await browserExpect(day("Kim", "2026-12-01")).toBeVisible();
  // In the month under way it is this week.
  await overtime();
  await browserExpect.poll(() => weeks.at(-1)).toBe("2026-12-14");
  // From the week on screen straight to a month: its own last week, not the one just left.
  await page.evaluate(() => (window as unknown as { openMenu: (s: object) => Promise<void> }).openMenu({ tab: "overtime", month: "2026-11" }));
  await browserExpect.poll(() => weeks.at(-1)).toBe("2026-11-23");
});

test("a name opens the person's month that the table shows, also where the address names none", async () => {
  await page.clock.setFixedTime(new Date("2026-12-16T09:00:00+09:00"));
  const asked: string[] = [];
  await open((m) => staff(m, 2));
  page.on("request", (r) => { if (/\/attendance\/people\/[^/]+\/month/.test(r.url())) asked.push(new URL(r.url()).searchParams.get("month")!); });
  await page.getByRole("button", { name: t("attendanceRecords.toolbar.prevMonth"), exact: true }).click();
  await browserExpect(day("Kim", "2026-11-02")).toBeVisible();
  await page.evaluate(() => (window as unknown as { openMenu: () => Promise<void> }).openMenu());
  await browserExpect(day("Kim", "2026-11-02")).toBeVisible();
  await grid().getByRole("link", { name: "Kim", exact: true }).click();
  await browserExpect.poll(() => asked).toEqual(["2026-11"]);
});

test("going back shows the month and the week that stood there, also where the address names none", async () => {
  await page.clock.setFixedTime(new Date("2026-12-02T09:00:00+09:00"));
  await open((m) => staff(m, 2));
  const go = (n: number) => page.evaluate((by) => (window as unknown as { go: (n: number) => void }).go(by), n);
  const period = page.getByRole("group", { name: t("attendance.period.label"), exact: true });
  const before = (unit: "attendance.week.prev" | "attendanceRecords.toolbar.prevMonth") => page.getByRole("button", { name: t(unit), exact: true });
  await page.evaluate(() => (window as unknown as { openMenu: () => Promise<void> }).openMenu());
  await before("attendanceRecords.toolbar.prevMonth").click();
  await browserExpect(day("Kim", "2026-11-02")).toBeVisible();
  await go(-1);
  await browserExpect(day("Kim", "2026-12-01")).toBeVisible();
  // An address that names its month opens on it, whatever the entry before kept; over another page and back it stays so.
  await go(1);
  await browserExpect(day("Kim", "2026-11-02")).toBeVisible();
  await page.evaluate(() => (window as unknown as { leave: () => Promise<void> }).leave());
  await browserExpect(grid()).toHaveCount(0);
  await go(-2);
  await browserExpect(day("Kim", "2026-12-01")).toBeVisible();
  await go(2);
  await browserExpect(grid()).toHaveCount(0);
  await go(-1);
  await browserExpect(day("Kim", "2026-11-02")).toBeVisible();
  await go(-1);
  await browserExpect(day("Kim", "2026-12-01")).toBeVisible();
  // This week reaches into November; the one before lies whole in it.
  await page.route("**/api/v1/attendance/week52?*", (route) =>
    route.fulfill({ json: { week_start: new URL(route.request().url()).searchParams.get("week_start"), items: [] } }));
  await page.getByRole("link", { name: t("attendance.tab.overtime"), exact: true }).click();
  await browserExpect(before("attendance.week.prev")).toBeVisible();
  const shown = await period.innerText();
  await before("attendance.week.prev").click();
  await browserExpect.poll(() => period.innerText()).not.toBe(shown);
  await go(-1);
  await browserExpect.poll(() => period.innerText()).toBe(shown);
});

test("the list under the table reaches the last exception by scrolling, the date first, and the head's count filters the table", async () => {
  await open((m) => staff(m, 12, (n, c) => (n < 6 && c.plan_kind === "WORK" ? { marks: ["NO_RECORD"] } : {})));
  const total = 6 * 23;
  await browserExpect(issues().locator("tbody tr").first().locator("td, th").first()).toHaveText("12-01");
  await browserExpect(async () => {
    await issues().locator("tbody tr").last().scrollIntoViewIfNeeded();
    expect(await issues().locator("tbody tr").count()).toBe(total);
  }).toPass();
  await browserExpect(issues().locator("tbody tr").last()).toContainText("12-31");
  await browserExpect(day("Lee 7", "2026-12-01")).toBeVisible();
  await page.getByRole("button", { name: new RegExp(`^${t("attendance.monthConsole.actions.reviewIssues")}`) }).click();
  await browserExpect(day("Lee 7", "2026-12-01")).toHaveCount(0);
  await browserExpect(day("Lee 5", "2026-12-01")).toHaveCount(1);
  await browserExpect(pane()).toHaveCount(0);
});

const widths = () => grid().locator("thead tr").first().locator("th").evaluateAll((cells) => cells.map((c) => c.getBoundingClientRect().width));
test.each([1440, 390])("at %i px wide the titles stay over a scrolled table, and no day changes its width", async (width) => {
  await open((m) => staff(m, 60), width);
  const before = await widths();
  const tops = () => grid().locator("thead th").evaluateAll((cells) => cells.map((c) => Math.round(c.getBoundingClientRect().top)));
  const top = await tops();
  await day("Kim", "2026-12-01").click();
  await page.keyboard.type("9-18, 19-21:30");
  expect(await widths()).toEqual(before);
  await page.keyboard.press("Enter");
  expect(await widths()).toEqual(before);
  await page.keyboard.press("Escape");
  await grid().locator("..").evaluate((el) => { el.scrollTop = 600; });
  await browserExpect(day("Lee 25", "2026-12-01")).toBeVisible();
  expect(await tops()).toEqual(top);
  expect(await widths()).toEqual(before);
  // Nothing of a row shows over the titles.
  const covered = await grid().locator("thead th").evaluateAll((cells) => cells.filter((c) => {
    const b = c.getBoundingClientRect(), box = c.closest("table")!.parentElement!.getBoundingClientRect();
    const x = b.left + b.width / 2, on = b.width > 0 && x > box.left && x < box.right && document.elementFromPoint(x, b.top + b.height / 2);
    return on && on.closest("tbody, tfoot");
  }).length);
  expect(covered).toBe(0);
});

test("a rest day is coloured for the person who has it, and its title only once it is everybody's", async () => {
  // Kim works Saturdays and rests on Mondays; the 25th is a holiday.
  await open((m) => staff(m, 3, (n, c) => {
    const at = new Date(`${c.date}T00:00:00Z`).getUTCDay();
    return c.date.endsWith("-25") ? { plan_kind: "PUBLIC_HOLIDAY" } : n === 0 && at === 6 ? { plan_kind: "WORK" } : n === 0 && at === 1 ? { plan_kind: "WEEKLY_HOLIDAY" } : {};
  }));
  const tone = (name: string, date: string) => day(name, date).getAttribute("data-tone");
  const title = (n: number) => grid().locator("thead th").filter({ hasText: new RegExp(`^${n}\\D`) }).getAttribute("data-tone");
  expect([await tone("Kim", "2026-12-05"), await tone("Lee 1", "2026-12-05"), await title(5)]).toEqual([null, "rest", null]);
  expect([await tone("Kim", "2026-12-07"), await tone("Lee 1", "2026-12-07"), await title(7)]).toEqual(["rest", null, null]);
  expect([await tone("Kim", "2026-12-06"), await tone("Lee 1", "2026-12-06"), await title(6)]).toEqual(["rest", "rest", "rest"]);
  expect([await tone("Kim", "2026-12-25"), await title(25)]).toEqual(["holiday", "holiday"]);
});
