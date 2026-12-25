// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as browserExpect, type Locator, type Page, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { createServer, type ViteDevServer } from "vite";
import type { components } from "@console/api/schema";
import { browserEngine, browserTestOptimizeDeps, type Browser, dropRoutes } from "../../../lib/browser-test";

const [fixtureUrl] = Object.values(import.meta.glob<string>("./month-tab.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));

type Month = components["schemas"]["AttendanceMonthGrid"];
type Cell = Month["rows"][number]["cells"][number];
const days = (m: string) => Array.from({ length: new Date(Date.UTC(Number(m.slice(0, 4)), Number(m.slice(5)), 0)).getUTCDate() }, (_, i) => `${m}-${String(i + 1).padStart(2, "0")}`);
const weekday = (date: string) => ![0, 6].includes(new Date(`${date}T00:00:00Z`).getUTCDay());
const person = (m: string, n: number, name: string, number: string, scheduled: boolean): Month["rows"][number] => ({
  employee_id: `00000000-0000-4000-8000-00000000000${n}`, employee_number: number, name, own: false, month_state: { state: "OPEN" },
  cells: days(m).map((date) => scheduled
    ? { date, plan_kind: weekday(date) ? "WORK" : "WEEKLY_HOLIDAY", recognised: 0, unrecognised: 0, not_worked: 0 }
    : { date, plan_kind: "NO_SCHEDULE", recognised: 0, unrecognised: 0, not_worked: 0, marks: ["NO_SCHEDULE"] }),
  totals: { recognised: 0, approved: 0, unrecognised: 0, not_worked: 0, blocking: scheduled ? 0 : days(m).length, decision: 0 },
});
// A month read before Kim's schedule was assigned, and after. Kim sorts first by number, so their exceptions lead the
// list only in the old read.
const month = (m: string, assigned: boolean): Month => ({
  month: m, people_total: 2, work_pattern_summary: assigned ? "Office 09-18" : null,
  rows: [person(m, 1, "Kim", "E-000001", assigned), person(m, 2, "Lee", "GN-0101", false)],
});

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/vite-month-tab-test", logLevel: "error",
    define: { "process.env.VIRT_ON": "true" },
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
}, 60_000);
afterAll(async () => {
  await browser?.close();
  await server?.close();
});

/** The tab over a held server whose answers `read` draws: each month's first read answers at once; later ones, and the first of `heldMonth`, wait for `release`. */
async function open(search: string, width = 1280, heldMonth?: string, read = month, second?: Month) {
  await dropRoutes(page);
  await page.setViewportSize({ width, height: 720 });
  const reads: string[] = [];
  const held: (() => void)[] = [];
  const release = () => held.splice(0).forEach((go) => go());
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/attendance/month?*", async (route: Route) => {
    const asked = new URL(route.request().url()).searchParams, m = asked.get("month")!;
    if (second && asked.has("cursor")) return route.fulfill({ json: { ...second, next_cursor: null } });
    reads.push(m);
    const again = reads.filter((r) => r === m).length > 1;
    if (again || m === heldMonth) await new Promise<void>((go) => held.push(go));
    // November's old read says it has a second page, which a kept December must not offer to load.
    await route.fulfill({ json: { ...read(m, again), next_cursor: second || (m === "2026-11" && !again) ? "page-2" : null } });
  });
  if (second) await page.route("**/api/v1/attendance/people/*/month?*", (route) => heldMonth === "person" ? void held.push(() => void route.fulfill({ json: {} })) : route.fulfill({ json: {} }));
  await page.route("**/month-tab-test*", (route) => route.fulfill({
    contentType: "text/html",
    body: `<html lang="ko"><div id="root"></div><script type="module" src="${fixtureUrl}"></script></html>`,
  }));
  await page.goto(`${server.resolvedUrls!.local[0]}month-tab-test?${search}`);
  const readsOf = (m: string) => reads.filter((r) => r === m).length;
  return { readsOf, release };
}

const grid = () => page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
const issues = () => page.getByRole("grid", { name: t("attendance.monthConsole.bottom.issuesTitle"), exact: true });
const day = (name: string, date: string) => grid().getByRole("gridcell", { name: new RegExp(`^${name} ${date}`) });
/** The grid's cells named for a date of `month`. */
const dated = (month: string) => grid().getByRole("gridcell", { name: new RegExp(` ${month}-\\d\\d`) });
/** The note an edit gets while the rows on screen are not the read asked for. */
const held = () => page.getByRole("status").filter({ hasText: t("attendanceRecords.grid.held") });
const unscheduled = () => new RegExp(t("attendanceRecords.mark.NO_SCHEDULE"));
const ready = () => browserExpect(page.getByRole("heading", { level: 1, name: t("attendance.title") })).toBeVisible();
const more = () => page.getByRole("button", { name: t("attendanceRecords.more", { shown: 2, total: 2 }), exact: true });

test.each([1280, 390] as const)("at %i px, a month a command changed is drawn from its re-read, never from the old read", async (width) => {
  const { readsOf, release } = await open("arrival=changed", width);
  // The page is up (head as on a first visit) and has asked for the month again.
  await ready();
  await browserExpect.poll(() => readsOf("2026-12")).toBe(2);
  // The old read (Kim unscheduled, their exceptions first in the list) would be drawn now and swapped when the
  // re-read lands, moving the rows under whatever the person is pressing.
  await browserExpect(grid()).toHaveCount(0);
  await browserExpect(issues()).toHaveCount(0);
  release();
  await browserExpect(day("Kim", "2026-12-01")).toBeVisible();
  await browserExpect(day("Kim", "2026-12-01")).not.toHaveAccessibleName(unscheduled());
  await browserExpect(issues().getByRole("row").nth(1)).toContainText("Lee");
  expect(readsOf("2026-12")).toBe(2);
});

test("a month no command changed draws at once, and keeps its rows while a later change re-reads", async () => {
  const { readsOf, release } = await open("arrival=clean");
  await browserExpect(issues().getByRole("row").nth(1)).toContainText("Kim");
  expect(readsOf("2026-12")).toBe(1);
  await page.evaluate(() => void (window as unknown as { changeMonth: () => unknown }).changeMonth());
  await browserExpect.poll(() => readsOf("2026-12")).toBe(2);
  // A background re-read: the rows and the period stepper stay as they are, not busy.
  await browserExpect(issues().getByRole("row").nth(1)).toContainText("Kim");
  await browserExpect(page.getByRole("group", { name: t("attendance.period.label"), exact: true })).toBeVisible();
  await browserExpect(page.locator("[data-read-region][aria-busy]")).toHaveCount(0);
  release();
  await browserExpect(issues().getByRole("row").nth(1)).toContainText("Lee");
});

test("stepping onto a month a command changed keeps the month on screen until its re-read lands", async () => {
  const { readsOf, release } = await open("arrival=clean");
  await browserExpect(day("Kim", "2026-12-01")).toHaveAccessibleName(unscheduled());
  // A command changes every month: the one on screen re-reads, the one before is marked stale.
  await page.evaluate(() => void (window as unknown as { changeMonth: () => unknown }).changeMonth());
  await browserExpect.poll(() => readsOf("2026-12")).toBe(2);
  release();
  await browserExpect(day("Kim", "2026-12-01")).not.toHaveAccessibleName(unscheduled());
  await page.getByRole("button", { name: t("attendanceRecords.toolbar.prevMonth"), exact: true }).click();
  await browserExpect.poll(() => readsOf("2026-11")).toBe(2);
  // Until November's re-read lands the grid keeps December, busy, as for a month never read: its rows under its own days.
  // November's old read (Kim unscheduled) is never drawn, nor the grid dropped to a loading placeholder.
  await browserExpect(page.locator("[data-read-region][aria-busy]")).not.toHaveCount(0);
  await browserExpect(day("Kim", "2026-12-01")).toBeVisible();
  await browserExpect(day("Kim", "2026-12-01")).not.toHaveAccessibleName(unscheduled());
  await browserExpect(dated("2026-11")).toHaveCount(0);
  await browserExpect(more()).toHaveCount(0);
  release();
  await browserExpect(page.locator("[data-read-region][aria-busy]")).toHaveCount(0);
  await browserExpect(day("Kim", "2026-11-02")).not.toHaveAccessibleName(unscheduled());
  expect(readsOf("2026-11")).toBe(2);
});

// December as the server answers it: Kim and Lee each with no record on the 1st and 2nd (blocking), with those 1sts
// saved, or with Kim's 1st kept past the schedule unapproved (a decision, and time outside the schedule).
const noRecord: Partial<Cell> = { marks: ["NO_RECORD"] };
const saved: Partial<Cell> = { entry_id: "00000000-0000-4000-8000-0000000000e1", entry_kind: "TIMES", segments: [{ start: 540, end: 1080 }], recognised: 480 };
const excess: Partial<Cell> = { ...saved, segments: [{ start: 540, end: 1152 }], unrecognised: 72, marks: ["UNAPPROVED_EXCESS"] };
const december = (first: { Kim: Partial<Cell>; Lee: Partial<Cell> }) => (m: string): Month => ({
  month: m, people_total: 2, work_pattern_summary: "Office 09-18",
  rows: (["Kim", "Lee"] as const).map((name, i) => {
    const on: Record<string, Partial<Cell>> = { [`${m}-01`]: first[name], [`${m}-02`]: noRecord };
    const cells = days(m).map((date) => ({ date, plan_kind: weekday(date) ? "WORK" : "WEEKLY_HOLIDAY", recognised: 0, unrecognised: 0, not_worked: 0, ...on[date] }) as Cell);
    const sum = (k: "recognised" | "unrecognised") => cells.reduce((n, c) => n + c[k], 0);
    const marked = (mark: string) => cells.filter((c) => c.marks?.includes(mark as never)).length;
    return {
      employee_id: `00000000-0000-4000-8000-00000000000${i + 1}`, employee_number: ["E-000001", "GN-0101"][i], name, own: false, month_state: { state: "OPEN" }, cells,
      totals: { recognised: sum("recognised"), approved: 0, unrecognised: sum("unrecognised"), not_worked: 0, blocking: marked("NO_RECORD"), decision: marked("UNAPPROVED_EXCESS") },
    };
  }),
});
const unrecorded = december({ Kim: noRecord, Lee: noRecord });

/** Answers a save, its preview and its batch undo at once: the two records close their blocking marks. */
async function answerSaves() {
  const none = { blocking: 0, decision: 0, info: 0 };
  const receipt = { batch_id: "00000000-0000-4000-8000-0000000000b1", saved: 2, unchanged: 0, closes: { ...none, blocking: 2 }, opens: none };
  await page.route("**/api/v1/attendance/entries/preview", async (route: Route) => {
    const { cells } = route.request().postDataJSON() as { cells: { employee_id: string; work_date: string }[] };
    await route.fulfill({ json: { cells: cells.map((c) => ({ employee_id: c.employee_id, work_date: c.work_date, status: "OK" })), ok: cells.length, unchanged: 0, refused: 0, conflicts: 0, closes: receipt.closes, opens: none } });
  });
  await page.route("**/api/v1/attendance/entries", (route) => route.fulfill({ status: 201, json: receipt }));
  await page.route("**/api/v1/attendance/batches/*/undo", (route) => route.fulfill({ json: receipt }));
}

const exception = (date: string, name: string) => issues().getByRole("row").filter({ hasText: date.slice(5) }).filter({ hasText: name });
/** Two frames: React has drawn what the last response changed. */
const frames = () => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
/** One locator for each element `all` finds now. */
const each = async (all: Locator) => [...Array(await all.count()).keys()].map((i) => all.nth(i));
/** Where the month draws what a re-read changes: the summary counts, the filter, and each exception row and cell. */
const drawn = async () => {
  const targets = [
    ...await each(page.locator(`dl[aria-label="${t("attendance.title")}"] dd:first-of-type`)),
    ...await each(page.getByRole("group", { name: t("attendance.monthConsole.filter.label") }).getByRole("button")),
    ...await each(issues().getByRole("row")),
    ...await each(issues().locator("td")),
  ];
  await frames();
  return Promise.all(targets.map((l) => l.boundingBox()));
};

// A result shown before its re-read lands puts the next press where the re-read then moves the rows.
test("a save and its batch undo answer only once the month re-read is drawn, and nothing below moves after", async () => {
  // December's reads in turn: before the save, after it, and after its undo; other months answer the first.
  const answers = [unrecorded, december({ Kim: excess, Lee: saved }), unrecorded];
  let asked = 0;
  const { readsOf, release } = await open("arrival=clean&look=console", 1280, undefined, (m) => answers[m === "2026-12" ? Math.min(asked++, 2) : 0]!(m));
  await answerSaves();
  await browserExpect(exception("2026-12-02", "Kim")).toBeVisible();
  for (const name of ["Kim", "Lee"]) {
    await day(name, "2026-12-01").click();
    await page.keyboard.type("9-18");
    await page.keyboard.press("Enter");
  }
  await grid().focus();
  await page.keyboard.press("ControlOrMeta+s");
  await page.getByRole("radio", { name: t("attendanceRecords.evidence.PAPER_SHEET") }).locator("xpath=ancestor::label[1]").click();
  const pending = page.getByRole("button", { name: t("attendanceRecords.save.saving") });
  const receipt = page.getByText(t("attendanceRecords.receipt.saved", { saved: 2, opens: 0 }));
  await page.getByRole("button", { name: t("attendanceRecords.save.commit", { count: 2 }), exact: true }).click();
  await browserExpect.poll(() => readsOf("2026-12")).toBe(2);
  await frames();
  expect(await receipt.count(), "no receipt while the month re-reads").toBe(0);
  await browserExpect(pending).toBeDisabled();
  release();
  await browserExpect(receipt).toBeVisible();
  const atReceipt = await drawn();
  await browserExpect(exception("2026-12-01", "Kim")).toContainText(t("attendanceRecords.mark.UNAPPROVED_EXCESS"));
  await browserExpect(issues().getByRole("row")).toHaveCount(4);
  expect(await drawn()).toEqual(atReceipt);
  // A later re-read would be held, not drawn: none was asked.
  expect(readsOf("2026-12")).toBe(2);

  await page.getByRole("button", { name: t("attendanceRecords.receipt.undo"), exact: true }).click();
  await page.getByRole("textbox", { name: new RegExp(`^${t("attendanceRecords.correct.reason")}`) }).fill("Typed on the wrong row");
  const note = page.getByText(t("attendanceRecords.undo.done", { count: 2 }));
  await page.getByRole("button", { name: t("attendanceRecords.undo.commit", { count: 2 }), exact: true }).click();
  await browserExpect.poll(() => readsOf("2026-12")).toBe(3);
  await frames();
  expect(await note.count(), "no undo note while the month re-reads").toBe(0);
  release();
  await browserExpect(note).toBeVisible();
  const atNote = await drawn();
  await browserExpect(issues().getByRole("row")).toHaveCount(5);
  expect(await drawn()).toEqual(atNote);
  expect(readsOf("2026-12")).toBe(3);
});

// A payroll question leads here by a link: the person may be on a later page, and the next key acts on their days.
// Whoever has gone on to a control before the row arrives keeps it.
test.each([false, true])("a link to a person's days opens on them, from a later page too, with the grid ready for a key (person at a control: %s)", async (busy) => {
  const choi = { ...person("2026-12", 9, "Choi", "ZZ-0009", true) };
  const control = page.getByRole("button", { name: t("attendanceRecords.toolbar.prevMonth"), exact: true });
  const { release } = await open(`arrival=clean&row=${choi.employee_id}&from=2026-12-28&to=2026-12-31`, 1280, busy ? "person" : undefined, unrecorded, { ...unrecorded("2026-12"), people_total: 3, rows: [choi] });
  if (busy) await control.focus();
  await browserExpect(async () => (release(), browserExpect(day("Choi", "2026-12-31")).toBeVisible({ timeout: 500 }))).toPass();
  await browserExpect(grid().getByRole("gridcell", { selected: true })).toHaveCount(4);
  await browserExpect(busy ? control : grid()).toBeFocused();
  await (busy ? page.getByRole("button", { name: t("attendanceRecords.rail.asScheduled"), exact: true }).click() : page.keyboard.press("="));
  await browserExpect(page.getByRole("status").filter({ hasText: t("attendanceRecords.fill.done", { filled: 4, unscheduled: 0, rest: 0, leave: 0, recorded: 0, locked: 0 }) })).toBeVisible();
});

// Last in the file: the clock these cases set stays on the page. Opened by the clock (KST), the tab shows its month; a step
// back to a month not read yet keeps the clock's month drawn whole, its rows under its own days, until the month before
// lands. Drawn under the new month's days, a row's cells shift when the right ones land (a mark widens a day), so a press
// aimed at one day lands on its neighbour, and a draft typed meanwhile is dated in a month the cell does not show.
// First working days, last days, and half past midnight on a 1st, when UTC is still on the month before.
test.each([
  ["2026-12-01T09:00", "2026-11"], ["2026-11-02T09:00", "2026-10"], ["2026-03-02T09:00", "2026-02"], ["2027-01-04T09:00", "2026-12"],
  ["2026-11-30T18:00", "2026-10"], ["2026-02-28T18:00", "2026-01"], ["2026-12-31T23:30", "2026-11"],
  ["2026-12-01T00:30", "2026-11"],
] as const)("opened at %s KST and stepped back, the grid keeps its own month whole until %s lands", async (now, before) => {
  await page.clock.setFixedTime(new Date(`${now}:00+09:00`));
  const { release } = await open("today&look=console", 1280, before);
  const shown = now.slice(0, 7);
  await browserExpect(day("Kim", `${shown}-01`)).toBeVisible();
  await page.getByRole("button", { name: t("attendanceRecords.toolbar.prevMonth"), exact: true }).click();
  await browserExpect(page.locator("[data-read-region][aria-busy]")).not.toHaveCount(0);
  await browserExpect(day("Kim", `${shown}-01`)).toBeVisible();
  await browserExpect(dated(before)).toHaveCount(0);
  // The stepper names the month asked for over the clock's month: nothing typed meanwhile is taken, and the note says why.
  await day("Kim", `${shown}-01`).click();
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await browserExpect(held()).toBeVisible();
  await browserExpect(grid().getByRole("gridcell", { name: /9-18/ })).toHaveCount(0);
  release();
  await browserExpect(day("Kim", days(before).at(-1)!)).toBeVisible();
  await browserExpect(page.locator("[data-read-region][aria-busy]")).toHaveCount(0);
  await browserExpect(dated(shown)).toHaveCount(0);
  await browserExpect(grid().getByRole("gridcell", { name: /9-18/ })).toHaveCount(0);
  // The head's tools are drawn again (not while busy), and count no draft.
  await browserExpect(page.getByRole("group", { name: t("attendance.period.label"), exact: true })).toBeVisible();
  await browserExpect(page.getByRole("status").filter({ hasText: new RegExp(`^${t("attendanceRecords.toolbar.unsaved", { count: 1, refused: 0 }).split(" · ")[0]} `) })).toHaveCount(0);
});

// A save sheet open over the clock's month goes while the month before is read, and ⌘S opens none meanwhile: answered after
// that month lands, a save would clear its cells from drafts no longer on screen.
test("no save sheet stays open or opens while a month is held", async () => {
  await page.clock.setFixedTime(new Date("2026-12-01T09:00:00+09:00"));
  const { release } = await open("today", 1280, "2026-11");
  const sheet = (m: string) => page.getByText(t("attendanceRecords.save.consequence", { month: fmtMonth(m) }));
  await day("Kim", "2026-12-01").click();
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await grid().focus();
  await page.keyboard.press("ControlOrMeta+s");
  await browserExpect(sheet("2026-12")).toBeVisible();
  await page.getByRole("button", { name: t("attendanceRecords.toolbar.prevMonth"), exact: true }).click();
  await browserExpect(page.locator("[data-read-region][aria-busy]")).not.toHaveCount(0);
  await browserExpect(sheet("2026-12")).toHaveCount(0);
  await grid().focus();
  await page.keyboard.press("ControlOrMeta+s");
  await browserExpect(held()).toBeVisible();
  await browserExpect(sheet("2026-12")).toHaveCount(0);
  await browserExpect(sheet("2026-11")).toHaveCount(0);
  release();
  await browserExpect(day("Kim", "2026-11-30")).toBeVisible();
  await browserExpect(sheet("2026-11")).toHaveCount(0);
});

// A held grid keeps the focus (it is not made inert): `[` pressed again steps on from the month asked for.
test("pressed twice from the grid, [ steps two months back while the first is still read", async () => {
  await page.clock.setFixedTime(new Date("2026-12-01T09:00:00+09:00"));
  const { release } = await open("today&look=console", 1280, "2026-11");
  await day("Kim", "2026-12-01").click();
  await page.keyboard.press("[");
  await browserExpect(page.locator("[data-read-region][aria-busy]")).not.toHaveCount(0);
  await browserExpect(grid()).toBeFocused();
  await page.keyboard.press("[");
  await browserExpect(day("Kim", "2026-10-01")).toBeVisible();
  await browserExpect(page.getByRole("group", { name: t("attendance.period.label"), exact: true }).getByText(fmtMonth("2026-10"), { exact: true })).toBeVisible();
  await browserExpect(grid()).toBeFocused();
  release();
});

// Held, the grid's other edits are refused the same way: Delete keeps a draft typed before the step, ⌘D fills it down to no
// one, and a paste opens no preview.
test("while a month is held, Delete, fill-down and a paste change no draft", async () => {
  await page.clock.setFixedTime(new Date("2026-12-01T09:00:00+09:00"));
  const { release } = await open("today&look=console", 1280, "2026-11");
  const drafted = () => grid().getByRole("gridcell", { name: /9-18/ });
  await day("Kim", "2026-12-01").click();
  await page.keyboard.type("9-18");
  await page.keyboard.press("Enter");
  await day("Kim", "2026-12-01").click();
  await page.keyboard.press("Shift+ArrowDown");
  await page.keyboard.press("[");
  await browserExpect(page.locator("[data-read-region][aria-busy]")).not.toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+d");
  await browserExpect(held()).toBeVisible();
  await page.keyboard.press("Delete");
  await page.evaluate(() => {
    const e = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(e, "clipboardData", { value: { getData: (type: string) => (type === "text/plain" ? "E-000001\t8-17" : "") } });
    document.activeElement?.dispatchEvent(e);
  });
  await browserExpect(drafted()).toHaveCount(1);
  await browserExpect(day("Kim", "2026-12-01")).toHaveAccessibleName(/9-18/);
  await browserExpect(page.getByRole("dialog", { name: t("attendanceRecords.paste.preview.title") })).toHaveCount(0);
  release();
  await browserExpect(day("Kim", "2026-11-30")).toBeVisible();
});
