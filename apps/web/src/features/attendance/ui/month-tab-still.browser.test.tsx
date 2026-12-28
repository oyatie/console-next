// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, describe, expect, test } from "vitest";
import { expect as browserExpect, type Page } from "@playwright/test";
import { t } from "@console/i18n";
import { monthStateText } from "../present";
import { person, serveMonthTab, type Month } from "./month-tab.browser-harness";

const tab = serveMonthTab(".cache/vite-month-tab-still-test");
let page: Page;
beforeAll(() => { page = tab.page(); });

const NAMES = ["Kim", "Lee", "Park", "Choi", "Jung", "Han"] as const;
const staff = (m: string): Month => ({
  month: m, people_total: NAMES.length, work_pattern_summary: "Office 09-18",
  rows: NAMES.map((name, i) => ({ ...person(m, i + 1, name, `E-00000${i + 1}`, true), own: name === "Han" })),
});
const grid = () => page.getByRole("grid", { name: t("attendanceRecords.grid.label"), exact: true });
const day = (name: string, date: string) => grid().getByRole("gridcell", { name: new RegExp(`^${name} ${date}`) });
const status = (text: string) => page.getByText(text).filter({ visible: true });
const frames = () => page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
const centre = async (name: string, date: string) => {
  const box = (await day(name, date).boundingBox())!;
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
};
const type = async (name: string, date: string, value: string) => {
  await day(name, date).click();
  await page.keyboard.type(value);
  await page.keyboard.press("Enter");
  await frames();
};
/** Both presses of a double press at one point of the screen: they belong to the person who lay there. */
const pressTwice = async (name: string, date: string) => {
  await day(name, date).scrollIntoViewIfNeeded();
  const { x, y } = await centre(name, date);
  await page.mouse.click(x, y);
  await frames();
  const after = await centre(name, date);
  expect({ first: "press moved the row", by: Math.round(after.y - y) }).toEqual({ first: "press moved the row", by: 0 });
  await page.mouse.dblclick(x, y);
  await browserExpect(page.locator(":focus")).toHaveAccessibleName(new RegExp(`^${name} ${date}`));
  await page.keyboard.press("Escape");
};

// A phone draws two rows over the list below, so there the second press is the second person's.
describe.each([[1440, "Park"], [390, "Lee"]] as const)("at %i px wide the table lies still under a double press", (width, THEY) => {
  const open = async (read = staff) => {
    const reads = await tab.open("arrival=clean", width, undefined, read);
    await page.setViewportSize({ width, height: width === 390 ? 844 : 900 });
    await browserExpect(day("Kim", "2026-12-01")).toBeVisible();
    return reads;
  };

  test("that leaves a refused square", async () => {
    await open();
    await type("Kim", "2026-12-01", "9-18+2");
    await day("Kim", "2026-12-01").click();
    await browserExpect(status(t("attendanceRecords.status.refused", { value: "9-18+2" }))).toBeVisible();
    await pressTwice(THEY, "2026-12-02");
  });

  test("that ends a selection of several squares, or begins one", async () => {
    await open();
    await day("Kim", "2026-12-01").click();
    const { y } = await centre(THEY, "2026-12-02");
    await page.keyboard.press("Shift+ArrowRight");
    await browserExpect(status(t("attendanceRecords.selection.count", { people: 1, days: 2, cells: 2 }))).toBeVisible();
    expect((await centre(THEY, "2026-12-02")).y).toBe(y);
    await pressTwice(THEY, "2026-12-02");
  });

  test("that clears a note", async () => {
    await open();
    await type("Han", "2026-12-01", "9-18");
    await browserExpect(status(t("attendanceRecords.grid.ownRow"))).toBeVisible();
    await pressTwice(THEY, "2026-12-02");
  });

  test("that leaves a person's closed day", async () => {
    await open((m) => ({ ...staff(m), rows: staff(m).rows.map((r, i) => (i ? r : { ...r, cells: r.cells.map((c, d) => (d ? c : { ...c, month_state: { state: "CLOSED" as const, lock_id: null, no_period_lock: true } })) })) }));
    const { y } = await centre(THEY, "2026-12-02");
    await day("Kim", "2026-12-01").click();
    await browserExpect(status(monthStateText({ state: "CLOSED", partly: false, lockId: null, noLock: true, relockAt: null }, "2026-12").text)).toBeVisible();
    expect((await centre(THEY, "2026-12-02")).y).toBe(y);
    await pressTwice(THEY, "2026-12-02");
  });

  test("that keeps the first unsaved value", async () => {
    await open();
    await day("Kim", "2026-12-01").click();
    await page.keyboard.type("9-18");
    await pressTwice(THEY, "2026-12-02");
    await browserExpect(day("Kim", "2026-12-01")).toHaveAccessibleName(/9-18/);
  });

  test("beside the receipt of a save, whose undo stays in reach", async () => {
    const { readsOf, release } = await open();
    const none = { blocking: 0, decision: 0, info: 0 };
    const receipt = { batch_id: "00000000-0000-4000-8000-0000000000b1", saved: 1, unchanged: 0, closes: none, opens: none };
    await page.route("**/api/v1/attendance/entries/preview", (route) => route.fulfill({ json: { cells: [{ employee_id: staff("2026-12").rows[0]!.employee_id, work_date: "2026-12-01", status: "OK" }], ok: 1, unchanged: 0, refused: 0, conflicts: 0, closes: none, opens: none } }));
    await page.route("**/api/v1/attendance/entries", (route) => route.fulfill({ status: 201, json: receipt }));
    await type("Kim", "2026-12-01", "9-18");
    const { y } = await centre(THEY, "2026-12-02");
    await grid().focus();
    await page.keyboard.press("ControlOrMeta+s");
    await page.getByRole("radio", { name: t("attendanceRecords.evidence.PAPER_SHEET") }).locator("xpath=ancestor::label[1]").click();
    await page.getByRole("button", { name: t("attendanceRecords.save.commit", { count: 1 }), exact: true }).click();
    await browserExpect.poll(() => readsOf("2026-12")).toBe(2);
    release();
    await browserExpect(status(t("attendanceRecords.receipt.saved", { saved: 1, opens: 0 }))).toBeVisible();
    expect((await centre(THEY, "2026-12-02")).y).toBe(y);
    await pressTwice(THEY, "2026-12-02");
    await browserExpect(page.getByRole("button", { name: t("attendanceRecords.receipt.undo"), exact: true })).toBeInViewport();
  });
});
