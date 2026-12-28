// SPDX-License-Identifier: LicenseRef-Proprietary
// The panels of the month come as scripts of their own: ahead of the press, or into a frame that stands from the press on.
import { beforeAll, expect, test } from "vitest";
import { expect as browserExpect, type Page } from "@playwright/test";
import { t } from "@console/i18n";
import { person, serveMonthTab } from "./month-tab.browser-harness";

const tab = serveMonthTab(".cache/vite-month-tab-parts-test");
let page: Page;
beforeAll(() => { page = tab.page(); });

const day = (name: string, date: string) => page.getByRole("gridcell", { name: new RegExp(`^${name} ${date}`) });
const SCRIPT = /\/ui\/(day-dock|save-dock|undo-batch-sheet)\.tsx/;
/** Opens the month and types one day; `held` scripts wait for the function this returns. */
async function open(width: number, held?: string) {
  const asked: string[] = [];
  let release = () => {};
  const free = new Promise<void>((go) => { release = go; });
  const note = (request: { url: () => string }) => { const name = SCRIPT.exec(request.url())?.[1]; if (name) asked.push(name); };
  page.removeAllListeners("request");
  page.on("request", note);
  await page.unrouteAll({ behavior: "ignoreErrors" });
  await tab.open("arrival=clean", width, undefined, (m) => ({ month: m, people_total: 1, work_pattern_summary: "Office 09-18", rows: [person(m, 1, "Kim", "E-000001", true)] }));
  if (held) await page.route(new RegExp(`/ui/${held}\\.tsx`), async (route) => { await free; await route.continue(); });
  await browserExpect(day("Kim", "2026-12-01")).toBeVisible();
  return { asked, release };
}
const type = async (value = "9-18") => {
  await day("Kim", "2026-12-01").click();
  await page.keyboard.type(value);
  await page.keyboard.press("Enter");
};
const loading = () => page.getByRole("status", { name: t("common.loading"), exact: true });

test("the panels are fetched while nobody has asked for one, and are drawn with the press", async () => {
  const { asked } = await open(1280);
  await browserExpect.poll(() => [...new Set(asked)].sort()).toEqual(["day-dock", "save-dock", "undo-batch-sheet"]);
  await page.waitForLoadState("networkidle");
  await type();
  // Read in the press's own turn, before the browser draws again.
  const seen = await page.getByRole("button", { name: t("attendanceRecords.toolbar.save") }).evaluate(async (button: HTMLButtonElement, wait) => {
    button.click();
    await new Promise((done) => queueMicrotask(() => queueMicrotask(() => done(undefined))));
    const pane = document.querySelector('[data-pane="record"]');
    return { open: pane !== null, waits: pane?.querySelector(`[aria-label="${wait}"]`) !== null };
  }, t("common.loading"));
  expect(seen).toEqual({ open: true, waits: false });
});

test.each([1280, 390])("at %i px a panel pressed for before its script is there stands at once, and stays where it is when it comes", async (width) => {
  const { release } = await open(width, "save-dock");
  await type();
  await page.keyboard.press("Meta+s");
  const panel = page.locator('[data-pane="record"], [role="dialog"]').filter({ hasText: t("attendanceRecords.save.title", { count: 1 }) });
  await browserExpect(loading()).toHaveCount(1);
  await browserExpect(panel).toBeVisible();
  const box = () => panel.evaluate((el) => { const head = el.querySelector("h2")!.getBoundingClientRect(), { x, y, width: w, height: h } = el.getBoundingClientRect(); return { panel: [x, y, w, h], head: [head.x, head.y] }; });
  const before = await box();
  release();
  await browserExpect(loading()).toHaveCount(0);
  await browserExpect(panel.getByRole("button", { name: t("attendance.close"), exact: true })).toBeVisible();
  expect(await box()).toEqual(before);
});
