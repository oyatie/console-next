// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element, type Route } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage, type Browser, type Page, platformFromAddress } from "../../../lib/browser-test";
import { todayKst } from "../../../lib/pure/today";
import { closedText, fillText } from "../present";

const [fixture] = Object.values(import.meta.glob<string>("./day-console-view.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
const marks = { blocking: 1, decision: 0, info: 0 };
const plan: components["schemas"]["AttendancePlan"] = { kind: "WORK", holiday_work: false, shift: { start: 540, end: 1080, breaks: [] } };
const recognition = { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 };
const LEE = "00000000-0000-4000-8000-000000000002";
const entry: components["schemas"]["AttendanceEntry"] = {
  id: "00000000-0000-4000-8000-0000000000e1", batch_id: "00000000-0000-4000-8000-0000000000b1", kind: "TIMES", segments: [{ start: 540, end: 1080 }],
  source: "MANUAL", evidence_kind: "PAPER_SHEET", undone: false, created_at: "2026-11-16T09:00:00Z", created_by_name: "Park",
};
const lee = { date: "2026-11-16", plan, marks: [], recognition, entry };
// Kim has no record for the day, typed in place on the board; Lee's recorded day is opened and corrected in the pane.
const board: components["schemas"]["AttendanceDayBoard"] = {
  date: "2026-11-16", judged: true, marks,
  ledger: { people: 2, no_schedule: 0, rest: 0, normal: 1, no_record: 1, pending: 0, missing_out: 0, absent: 0, outside: 0, trip: 0, late_or_early: 0 },
  groups: [{ workplace_id: "00000000-0000-4000-8000-0000000000a1", name: "Head office", people: 2, normal: 1, no_schedule: 0, marks, hidden: 0, rows: [{
    employee_id: "00000000-0000-4000-8000-000000000001", employee_number: "E-1", name: "Kim", own: false, month_state: { state: "OPEN" },
    day: { date: "2026-11-16", plan, marks: ["NO_RECORD"], recognition },
  }, { employee_id: LEE, employee_number: "E-2", name: "Lee", own: false, month_state: { state: "OPEN" }, day: lee }] }],
};
const leeMonth: components["schemas"]["AttendancePersonMonth"] = {
  employee_id: LEE, employee_number: "E-2", name: "Lee", month: "2026-11", days: [lee], history: [], provisional: false, month_state: { state: "OPEN" },
  totals: { recognised: 0, approved: 0, unrecognised: 0, not_worked: 0, blocking: 0, decision: 0 },
};

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/vite-day-console-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await platformFromAddress(page);
  await page.route("**/api/v1/**", route => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/access/me", route => route.fulfill({ json: { is_ops: true, entries: [] } }));
  await page.route("**/api/v1/attendance/days?*", route => route.fulfill({ json: board }));
  await page.route(`**/api/v1/attendance/people/${LEE}/month?*`, route => route.fulfill({ json: leeMonth }));
  await page.route("**/day-console-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Day board</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// The save takes Command or Control, as the month grid's does; its cap names the key this system's keyboard has.
test.each([{ platform: "Win32", cap: "Ctrl+S", chord: "Control+s" }, { platform: "MacIntel", cap: "⌘S", chord: "Meta+s" }])("on $platform the day board's save shows $cap, announces its chord, and the chord opens the save pane from the typed day", async ({ platform, cap, chord }) => {
  const field = page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name: "Kim" }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=${platform}`, field);
  await field.fill("9-18");
  const save = page.getByRole("button", { name: t("attendanceRecords.toolbar.save"), exact: true });
  await element(save.locator("kbd")).toHaveText(cap);
  // The cap is hidden from assistive technology, so the button names its chord itself.
  await element(save).toHaveAttribute("aria-keyshortcuts", "Meta+S Control+S");
  await page.keyboard.press(chord);
  await element(page.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 1 }), exact: true })).toBeVisible();
}, 60_000);

// The record pane is not a dialog, so the page-wide chord would otherwise swap a half-typed correction for the save pane.
test("the save chord pressed inside a correction leaves the correction and its typed text in place", async () => {
  const field = page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name: "Kim" }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, field);
  await field.fill("9-18");
  await page.getByRole("button", { name: t("attendanceRecords.board.open"), exact: true }).click();
  await page.getByRole("button", { name: t("attendanceRecords.day.correct"), exact: true }).click();
  const after = page.getByRole("textbox", { name: t("attendanceRecords.correct.after") });
  const reason = page.getByRole("textbox", { name: t("attendanceRecords.correct.reason") });
  await after.fill("9-19");
  await reason.fill("Clock-out written on the paper sheet");
  await page.keyboard.press("Control+s");
  await element(page.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 1 }), exact: true })).toHaveCount(0);
  await element(after).toHaveValue("9-19");
  await element(reason).toHaveValue("Clock-out written on the paper sheet");
  // The form's own back, after the pane head's: it returns the pane to the day without asking about the typed text.
  await page.getByRole("button", { name: t("attendanceRecords.back"), exact: true }).last().click();
  // From the pane's day view the chord still does nothing; from the board it opens the save pane.
  await page.getByRole("button", { name: t("attendanceRecords.day.correct"), exact: true }).focus();
  await page.keyboard.press("Control+s");
  await element(page.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 1 }), exact: true })).toHaveCount(0);
  await field.focus();
  await page.keyboard.press("Control+s");
  await element(page.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 1 }), exact: true })).toBeVisible();
}, 60_000);

// Whoever clocked and has no record is somebody's question, not a day as scheduled.
test("the press that records a group as scheduled leaves out a person with clock times and no record", async () => {
  const [group] = board.groups;
  const choi = { ...group!.rows[0]!, employee_id: "00000000-0000-4000-8000-000000000003", employee_number: "E-3", name: "Choi" };
  const clocked = { ...choi, day: { ...choi.day, clock: { in_minutes: 540, out_minutes: 720, clocked_minutes: 180 } } };
  await page.route("**/api/v1/attendance/days?*", route => route.fulfill({ json: { ...board, groups: [{ ...group, people: 3, rows: [group!.rows[0], clocked, group!.rows[1]] }] } }));
  const field = (name: string) => page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, field("Kim"));
  await page.getByRole("button", { name: t("attendanceRecords.rail.asScheduled"), exact: true }).click();
  await element(page.getByRole("status").filter({ hasText: fillText({ filled: 1, skipped: { clocked: 1, recorded: 1 } }) })).toBeVisible();
  await element(field("Kim")).toHaveValue("=");
  await element(field("Choi")).toHaveValue("");
  await page.route("**/api/v1/attendance/days?*", route => route.fulfill({ json: board }));
}, 60_000);

// With nothing typed there is nothing to save, so the chord opens no save pane.
test("the save chord pressed before any day is typed opens no save pane", async () => {
  const field = page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name: "Kim" }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, field);
  await field.focus();
  await page.keyboard.press("Control+s");
  await element(page.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 0 }), exact: true })).toHaveCount(0);
}, 60_000);

// Focus can leave the pane for the board while a correction stays open; the chord must neither swap it for the save pane nor reach the browser's own Save.
test("the save chord pressed on the board while a correction is open keeps the correction and is never the browser's Save", async () => {
  const field = page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name: "Kim" }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, field);
  await field.fill("9-18");
  await page.getByRole("button", { name: t("attendanceRecords.board.open"), exact: true }).click();
  await page.getByRole("button", { name: t("attendanceRecords.day.correct"), exact: true }).click();
  const reason = page.getByRole("textbox", { name: t("attendanceRecords.correct.reason") });
  await reason.fill("Clock-out written on the paper sheet");
  await field.click();
  await page.evaluate(() => window.addEventListener("keydown", e => { document.body.dataset.prevented = String(e.defaultPrevented); }));
  await page.keyboard.press("Control+s");
  await element(page.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 1 }), exact: true })).toHaveCount(0);
  await element(reason).toHaveValue("Clock-out written on the paper sheet");
  await element(page.locator("body")).toHaveAttribute("data-prevented", "true");
}, 60_000);

// The question a paper roster answers: a night shift that began the day before is still at work at six, the office is not.
test("a time typed over the day lists who is at work then, by workplace, and emptying it brings the day back", async () => {
  const [office] = board.groups, [kim] = office!.rows;
  const nightPlan = { ...plan, shift: { start: 1320, end: 1860, breaks: [{ start: 1560, end: 1620 }] } };
  const night = (id: string, name: string, date: string) => ({ ...kim!, employee_id: id, employee_number: `E-${name}`, name, day: { date, plan: nightPlan, marks: [], recognition } });
  const plant = (rows: ReturnType<typeof night>[]) => ({ ...office!, workplace_id: "00000000-0000-4000-8000-0000000000a2", name: "Plant › Crew B", people: rows.length, rows });
  const asked: string[] = [];
  await page.route("**/api/v1/attendance/days?*", route => {
    const search = new URL(route.request().url()).searchParams, date = search.get("date")!;
    asked.push(`${date} ${search.get("rows")}`);
    return route.fulfill({ json: { ...board, date, groups: date === "2026-11-16" ? [office, plant([night("n2", "Night Two", date)])] : [plant([night("n1", "Night One", date)])] } });
  });
  const kimsDay = page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name: "Kim" }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, kimsDay);
  const time = page.getByRole("textbox", { name: t("attendanceOverview.moment.field"), exact: true });
  const people = () => page.getByRole("row").getByRole("link");
  await time.pressSequentially("6");
  // Half a time is no question yet.
  await element(kimsDay).toBeVisible();
  await time.fill("06:00");
  await time.press("Enter");
  await element(people()).toHaveText(["Night One"]);
  await element(page.getByRole("row", { name: /Night One/ })).toContainText(t("attendanceOverview.moment.before", { hours: "22:00–07:00 (+1)" }));
  expect(asked).toEqual(expect.arrayContaining(["2026-11-16 all", "2026-11-15 all"]));
  await time.fill("23:30");
  await time.press("Enter");
  await element(people()).toHaveText(["Night Two"]);
  await time.fill("10:00");
  await time.press("Enter");
  await element(people()).toHaveText(["Kim", "Lee"]);
  await time.fill("20:00");
  await time.press("Enter");
  await element(page.getByText(t("attendanceOverview.moment.nobody", { time: "20:00" }), { exact: true })).toBeVisible();
  await page.getByRole("button", { name: t("attendanceOverview.moment.clear"), exact: true }).click();
  await element(kimsDay).toBeVisible();
  await element(time).toHaveValue("");
  await page.unroute("**/api/v1/attendance/days?*");
  await page.route("**/api/v1/attendance/days?*", route => route.fulfill({ json: board }));
}, 60_000);

test("the scale in the head stands over every row's bar, with the hours beside it", async () => {
  const field = page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name: "Kim" }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, field);
  const edges = (box: { x: number; width: number } | null) => [box!.x, box!.x + box!.width].map(Math.round);
  const scale = edges(await page.locator("[data-board-head] svg").boundingBox());
  const bars = page.locator('[data-day-row] svg[viewBox$=" 20"]');
  await element(bars).toHaveCount(2);
  for (const bar of await bars.all()) expect(edges(await bar.boundingBox())).toEqual(scale);
  await element(page.locator("[data-day-row]").first()).toContainText("09:00–18:00");
}, 60_000);

test("an arrow pressed right after a typed day steps from that day, although the page has yet to follow", async () => {
  const day = page.getByRole("textbox", { name: t("uiDate.calendar.label"), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32&slow=400`, day);
  await day.click();
  await page.keyboard.type("2026-11-02");
  const next = page.waitForRequest(request => request.url().includes("date=2026-11-03"));
  await page.getByRole("button", { name: t("attendanceRecords.toolbar.nextDay"), exact: true }).click();
  await next;
  await element(day).toHaveValue(fmtDate("2026-11-03", { weekday: "short" }));
}, 60_000);

test("a typed day opens on Enter, not while it is still typed", async () => {
  const day = page.getByRole("textbox", { name: t("uiDate.calendar.label"), exact: true }), asked: string[] = [];
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, day);
  page.on("request", request => { if (request.url().includes("date=2026-11-02")) asked.push(request.url()); });
  await day.click();
  await page.keyboard.type("2026-11-02");
  await page.evaluate(() => new Promise(resolve => { setTimeout(resolve, 300); }));
  expect(asked).toEqual([]);
  await page.keyboard.press("Enter");
  await expect.poll(() => asked.length).toBeGreaterThan(0);
}, 60_000);

test("a day the calendar does not have is refused in words, and today stands there", async () => {
  const day = page.getByRole("textbox", { name: t("uiDate.calendar.label"), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32&date=2026-02-30`, day);
  await element(page.getByText(t("uiDate.bad.day", { month: 2, day: 30 }))).toBeVisible();
  await element(day).toHaveValue(fmtDate(todayKst(), { weekday: "short" }));
}, 60_000);

// Today at ten: Choi and Han are at work, Yoon has nothing recorded, and Seo, at work, belongs to no department.
test("the people at work open in their group, are typed there, and keep their names when the group is folded again", async () => {
  const [group] = board.groups, kim = group!.rows[0]!, unit = "00000000-0000-4000-8000-0000000000c1", asked: string[] = [];
  const at = (n: number, name: string): typeof kim => ({ ...kim, employee_id: `00000000-0000-4000-8000-00000000001${n}`, employee_number: `E-1${n}`, name,
    day: { ...kim.day, marks: [], entry: { ...entry, kind: "CLOCK_IN_ONLY", segments: [{ start: 540, end: 541 }] } } });
  const yoon = { ...at(3, "Yoon"), day: { ...kim.day, marks: [] } };
  const groups: typeof board.groups = [
    { ...group!, unit_id: unit, name: "Production", people: 4, normal: 0, hidden: 3, clocked_in: 2, waiting: 1, rows: [kim] },
    { ...group!, unit_id: undefined, people: 1, normal: 0, hidden: 1, clocked_in: 1, waiting: 0, marks: { blocking: 0, decision: 0, info: 0 }, rows: [] },
  ];
  await page.route("**/api/v1/attendance/days?*", route => {
    const q = new URL(route.request().url()).searchParams, part = q.get("rows");
    if (part) asked.push(`${part} ${q.get("unit_id")}`);
    const rows = part === "waiting" ? [yoon] : q.get("unit_id") ? [at(1, "Choi"), at(2, "Han")] : [at(4, "Seo")];
    return route.fulfill({ json: { ...board, judged: false, ledger: { ...board.ledger, people: 5, normal: 0, pending: 4, clocked_in: 3 },
      groups: part ? groups.filter(g => (g.unit_id ?? null) === q.get("unit_id")).map(g => ({ ...g, rows })) : groups } });
  });
  const line = (part: "clocked_in" | "waiting", count: number) => page.getByRole("button", { name: `${t(`attendanceOverview.day.part.${part}`)} ${t("attendance.people", { count })}`, exact: true });
  const out = (name: string) => page.getByRole("textbox", { name: t("attendanceRecords.board.out", { name }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, line("clocked_in", 2));
  await element(line("waiting", 1)).toHaveAttribute("aria-expanded", "false");
  await line("clocked_in", 2).focus();
  await page.keyboard.press("Enter");
  // Out before in, which the save names as left behind.
  await out("Han").fill("8");
  await element(out("Seo")).toHaveCount(0);
  await line("clocked_in", 1).click();
  await element(out("Seo")).toBeVisible();
  expect(asked).toEqual([`clocked_in ${unit}`, "clocked_in null"]);
  await line("clocked_in", 2).click();
  await element(out("Han")).toHaveCount(0);
  await page.getByRole("button", { name: t("attendanceRecords.toolbar.save"), exact: true }).click();
  await element(page.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 1 }), exact: true })).toContainText("Han");
}, 60_000);

// A day typed for somebody whose line is folded after a reload, and not a time: the page asks who that is.
test("a typed day that can't be saved names its person, although they are not on the page", async () => {
  const [group] = board.groups, kim = group!.rows[0]!;
  await page.route("**/api/v1/attendance/days?*", route => {
    const all = new URL(route.request().url()).searchParams.get("rows") === "all";
    return route.fulfill({ json: { ...board, groups: [{ ...group, hidden: all ? 0 : 1, waiting: all ? 0 : 1, rows: all ? [kim] : [] }] } });
  });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32&typed=${kim.employee_id}`, page.getByRole("button", { name: t("attendanceRecords.toolbar.save"), exact: true }));
  await page.getByRole("button", { name: t("attendanceRecords.toolbar.save"), exact: true }).click();
  await element(page.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 1 }), exact: true })).toContainText("Kim");
}, 60_000);

// On a phone the field's name is hidden, and it holds the person's: a long one took the whole page sideways with it.
test("a long name leaves the day board at the width of a phone", async () => {
  const name = "Maximiliana Konstantinopoulou Montgomery", [group] = board.groups;
  const long = (route: Route) => route.fulfill({ json: { ...board, groups: [{ ...group, rows: group!.rows.map(r => ({ ...r, name })) }] } });
  await page.route("**/api/v1/attendance/days?*", long);
  await page.setViewportSize({ width: 390, height: 900 });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name }), exact: true }));
  element(await page.evaluate(() => document.scrollingElement!.scrollWidth)).toBe(390);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.unroute("**/api/v1/attendance/days?*", long);
}, 60_000);

// Last in the file: its board stays on the page. Half of Choi's day is approved leave, and Han's hours are typed already.
test("the press that records a group as scheduled leaves half a day of leave and a day already typed", async () => {
  const [group] = board.groups, kim = group!.rows[0]!;
  const choi = { ...kim, employee_id: "00000000-0000-4000-8000-000000000003", employee_number: "E-3", name: "Choi", day: { ...kim.day, half_leave: ["AM"] } };
  const han = { ...kim, employee_id: "00000000-0000-4000-8000-000000000004", employee_number: "E-4", name: "Han" };
  await page.route("**/api/v1/attendance/days?*", route => route.fulfill({ json: { ...board, groups: [{ ...group, people: 3, rows: [kim, choi, han] }] } }));
  const field = (name: string) => page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, field("Kim"));
  await field("Han").fill("9-12");
  await page.getByRole("button", { name: t("attendanceRecords.rail.asScheduled"), exact: true }).click();
  await element(page.getByRole("status").filter({ hasText: fillText({ filled: 1, skipped: { leave: 1, drafted: 1 } }) })).toBeVisible();
  await element(field("Kim")).toHaveValue("=");
  await element(field("Choi")).toHaveValue("");
  await element(field("Han")).toHaveValue("9-12");
}, 60_000);

// Read again after the refusal, the row takes no value any more: its typed day must not hold up the colleague's.
test.each([
  { met: "a colleague who can record it", code: "own_row", now: { own: true }, why: () => t("attendanceRecords.grid.ownRow") },
  { met: "a closed month", code: "entry_month_closed", now: { month_state: { state: "CLOSED" as const } }, why: () => closedText("2026-11-16") },
])("a typed day that meets $met is given up in words, and the colleague's day is saved", async ({ code, now, why }) => {
  const [office] = board.groups, [kim] = office!.rows, choi = { ...kim!, employee_id: "00000000-0000-4000-8000-000000000003", employee_number: "E-3", name: "Choi" };
  let refused = false;
  const asked: string[][] = [];
  await page.route("**/api/v1/attendance/days?*", route => route.fulfill({ json: { ...board, groups: [{ ...office, people: 2, rows: [refused ? { ...kim, ...now } : { ...kim, own_alone: code === "own_row" }, choi] }] } }));
  await page.route("**/api/v1/attendance/entries/preview", route => {
    const { cells } = route.request().postDataJSON() as { cells: components["schemas"]["AttendanceCellInput"][] };
    asked.push(cells.map(c => c.employee_id));
    const answers = cells.map(({ employee_id, work_date }) => employee_id === kim!.employee_id
      ? { employee_id, work_date, status: "REFUSED", code, approves_minutes: 0 } : { employee_id, work_date, status: "OK", approves_minutes: 0 });
    refused ||= answers.some(c => c.status === "REFUSED");
    return route.fulfill({ json: { cells: answers, ok: 1, unchanged: 0, refused: answers.length - 1, opens: marks, closes: marks } });
  });
  const field = (name: string) => page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, field("Kim"));
  await field("Kim").fill("9-18");
  await field("Choi").fill("9-17");
  await page.keyboard.press("Control+s");
  const pane = page.getByRole("complementary", { name: t("attendanceRecords.save.title", { count: 1 }), exact: true });
  await element(pane).toBeVisible();
  await element(page.getByRole("status").filter({ hasText: `Kim 9-18 · ${why()}` })).toBeVisible();
  await element(field("Kim")).toHaveCount(0);
  await element(field("Choi")).toHaveValue("9-17");
  await element(pane.getByText(t("attendanceRecords.save.left", { count: 1 }))).toHaveCount(0);
  await element.poll(() => asked.at(-1)).toEqual([choi.employee_id]);
  await page.route("**/api/v1/attendance/entries", route => route.fulfill({ status: 201, json: { batch_id: entry.batch_id, saved: 1, unchanged: 0, opens: { ...marks, blocking: 0 }, closes: marks } }));
  await pane.getByRole("radio", { name: t("attendanceRecords.evidence.PAPER_SHEET"), exact: true }).locator("xpath=ancestor::label[1]").click();
  await pane.getByRole("button", { name: t("attendanceRecords.save.commit", { count: 1 }), exact: true }).click();
  await element(page.getByRole("status").filter({ hasText: t("attendanceRecords.receipt.saved", { saved: 1, opens: 0 }) })).toContainText(`Kim 9-18 · ${why()}`);
}, 60_000);

// Nothing is left to save then, so the pane goes and the line behind it says why.
test("the only typed day given up closes the save pane over the line that says so", async () => {
  const [office] = board.groups, [kim] = office!.rows;
  let refused = false;
  await page.route("**/api/v1/attendance/days?*", route => route.fulfill({ json: { ...board, groups: [{ ...office, rows: [{ ...kim, own: refused }] }] } }));
  await page.route("**/api/v1/attendance/entries/preview", route => {
    refused = true;
    return route.fulfill({ json: { cells: [{ employee_id: kim!.employee_id, work_date: "2026-11-16", status: "REFUSED", code: "own_row", approves_minutes: 0 }], ok: 0, unchanged: 0, refused: 1, opens: marks, closes: marks } });
  });
  const field = page.getByRole("textbox", { name: t("attendanceRecords.board.record", { name: "Kim" }), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}day-console-test?platform=Win32`, field);
  await field.fill("9-18");
  await page.keyboard.press("Control+s");
  await element(page.getByRole("status").filter({ hasText: `Kim 9-18 · ${t("attendanceRecords.grid.ownRow")}` })).toBeVisible();
  await element(page.locator("[data-pane]")).toHaveCount(0);
}, 60_000);
