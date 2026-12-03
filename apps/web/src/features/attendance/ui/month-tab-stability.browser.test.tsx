// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as browserExpect, type Locator, type Page, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { createServer, type ViteDevServer } from "vite";
import type { components } from "@console/api/schema";
import { browserEngine, browserTestOptimizeDeps, type Browser } from "../../../lib/browser-test";

// The month tab's layout as reads and commands land: what a person reads or is about to press stays where it is.
const [fixtureUrl] = Object.values(import.meta.glob<string>("./month-tab.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));

type Month = components["schemas"]["AttendanceMonthGrid"];
type Cell = Month["rows"][number]["cells"][number];
const days = (m: string) => Array.from({ length: new Date(Date.UTC(Number(m.slice(0, 4)), Number(m.slice(5)), 0)).getUTCDate() }, (_, i) => `${m}-${String(i + 1).padStart(2, "0")}`);
const weekday = (date: string) => ![0, 6].includes(new Date(`${date}T00:00:00Z`).getUTCDay());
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

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/vite-month-tab-stability-test", logLevel: "error",
    define: { "process.env.VIRT_ON": "true" },
    optimizeDeps: { ...browserTestOptimizeDeps, entries: ["apps/web/src/features/attendance/ui/month-tab.browser-fixture.tsx"] },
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

/** The tab in Console over a server whose December reads answer `answers` in turn, each after the first 300 ms late. */
async function serve(answers: readonly ((m: string) => Month)[]) {
  await page.unrouteAll({ behavior: "ignoreErrors" });
  let asked = 0;
  let served = 0;
  const none = { blocking: 0, decision: 0, info: 0 };
  const receipt = { batch_id: "00000000-0000-4000-8000-0000000000b1", saved: 2, unchanged: 0, closes: { ...none, blocking: 2 }, opens: none };
  await page.route("**/api/v1/**", (route) => route.fulfill({ status: 404, json: { code: "not_found" } }));
  await page.route("**/api/v1/attendance/month?*", async (route: Route) => {
    const m = new URL(route.request().url()).searchParams.get("month")!;
    if (m !== "2026-12") return route.fulfill({ json: answers[0]!(m) });
    const n = asked++;
    if (n > 0) await new Promise((go) => setTimeout(go, 300));
    await route.fulfill({ json: answers[Math.min(n, answers.length - 1)]!(m) });
    served++;
  });
  await page.route("**/api/v1/attendance/entries/preview", async (route: Route) => {
    const { cells } = route.request().postDataJSON() as { cells: { employee_id: string; work_date: string }[] };
    await route.fulfill({ json: { cells: cells.map((c) => ({ employee_id: c.employee_id, work_date: c.work_date, status: "OK" })), ok: cells.length, unchanged: 0, refused: 0, conflicts: 0, closes: receipt.closes, opens: none } });
  });
  await page.route("**/api/v1/attendance/entries", (route) => route.fulfill({ status: 201, json: receipt }));
  await page.route("**/api/v1/attendance/batches/*/undo", (route) => route.fulfill({ json: receipt }));
  await page.route("**/month-tab-test*", (route) => route.fulfill({
    contentType: "text/html",
    body: `<html lang="ko"><div id="root"></div><script type="module" src="${fixtureUrl}"></script></html>`,
  }));
  await page.goto(`${server.resolvedUrls!.local[0]}month-tab-test?arrival=clean&look=console`);
  return () => served;
}

const grid = () => page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
const issues = () => page.getByRole("grid", { name: t("attendance.monthConsole.bottom.issuesTitle"), exact: true });
const exception = (date: string, name: string) => issues().getByRole("row").filter({ hasText: date.slice(5) }).filter({ hasText: name });
/** Where each target is drawn, once two frames have laid out what the last response changed. */
const boxes = async (targets: readonly Locator[]) => {
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  return Promise.all(targets.map((l) => l.boundingBox()));
};

// The live journey: the next press came right after the receipt, and the re-read landing under it moved the
// exceptions (and the check button on each) two rows up.
test("a save and its batch undo answer once the month they change is drawn: nothing under the next press moves", async () => {
  const served = await serve([unrecorded, december({ Kim: saved, Lee: saved }), unrecorded]);
  await browserExpect(exception("2026-12-02", "Kim")).toBeVisible();
  for (const name of ["Kim", "Lee"]) {
    await grid().getByRole("gridcell", { name: new RegExp(`^${name} 2026-12-01`) }).click();
    await page.keyboard.type("9-18");
    await page.keyboard.press("Enter");
  }
  await grid().focus();
  await page.keyboard.press("ControlOrMeta+s");
  await page.getByRole("radio", { name: t("attendanceRecords.evidence.PAPER_SHEET") }).locator("xpath=ancestor::label[1]").click();
  await page.getByRole("button", { name: t("attendanceRecords.save.commit", { count: 2 }), exact: true }).click();
  const left = [exception("2026-12-02", "Kim"), exception("2026-12-02", "Lee")];
  await browserExpect(page.getByText(t("attendanceRecords.receipt.saved", { saved: 2, opens: 0 }))).toBeVisible();
  const atReceipt = await boxes(left);
  await browserExpect.poll(served).toBe(2);
  expect(await boxes(left)).toEqual(atReceipt);
  await browserExpect(issues().getByRole("row")).toHaveCount(3);

  await page.getByRole("button", { name: t("attendanceRecords.receipt.undo"), exact: true }).click();
  await page.getByRole("textbox", { name: new RegExp(`^${t("attendanceRecords.correct.reason")}`) }).fill("Typed on the wrong row");
  await page.getByRole("button", { name: t("attendanceRecords.undo.commit", { count: 2 }), exact: true }).click();
  await browserExpect(page.getByText(t("attendanceRecords.undo.done", { count: 2 }))).toBeVisible();
  const atNote = await boxes(left);
  await browserExpect.poll(served).toBe(3);
  expect(await boxes(left)).toEqual(atNote);
  await browserExpect(issues().getByRole("row")).toHaveCount(5);
});

/** One locator for each element `all` finds now. */
const each = async (all: Locator) => [...Array(await all.count()).keys()].map((i) => all.nth(i));
/**
 * Where `targets` are drawn, with `style` added, before and after an unattended re-read (another person's save, the
 * live stream's echo) with the same people and exceptions, in which Kim's 1st is kept past the schedule: a total and
 * its meta line appear.
 */
async function acrossReread(targets: () => Promise<Locator[]>, style = "") {
  const served = await serve([unrecorded, december({ Kim: excess, Lee: noRecord })]);
  await browserExpect(exception("2026-12-02", "Kim")).toBeVisible();
  if (style) await page.addStyleTag({ content: style });
  const drawn = await targets();
  const before = await boxes(drawn);
  await page.evaluate(() => void (window as unknown as { changeMonth: () => unknown }).changeMonth());
  await browserExpect.poll(served).toBe(2);
  await browserExpect(exception("2026-12-01", "Kim")).toContainText(t("attendanceRecords.mark.UNAPPROVED_EXCESS"));
  await browserExpect(page.getByText(t("attendance.monthConsole.summary.unapprovedMeta", { duration: "1:12" }), { exact: true })).toBeVisible();
  return { before, after: await boxes(drawn) };
}

const summary = () => `dl[aria-label="${t("attendance.title")}"]`;
test("every count in the month's summary keeps its place when a re-read adds its meta line", async () => {
  const { before, after } = await acrossReread(() => each(page.locator(`${summary()} dd:first-of-type`)));
  expect(after).toEqual(before);
});

test("the month's summary counts share one line, and keep it, when a label wraps", async () => {
  // Go-live lets its labels wrap; narrow tiles here wrap the longer labels to two lines.
  const dl = summary();
  const { before, after } = await acrossReread(() => each(page.locator(`${dl} dd:first-of-type`)), `${dl} { max-inline-size: 30rem } ${dl} dt { white-space: normal }`);
  // The text's own height: the label cell itself stretches to its row.
  const labels = await page.locator(`${dl} dt`).evaluateAll((dts) => dts.map((dt) => {
    const text = document.createRange();
    text.selectNodeContents(dt);
    return text.getBoundingClientRect().height;
  }));
  expect(new Set(labels).size, "some labels wrap and some do not").toBeGreaterThan(1);
  expect(new Set(before.map((box) => box!.y)).size).toBe(1);
  expect(after).toEqual(before);
});
