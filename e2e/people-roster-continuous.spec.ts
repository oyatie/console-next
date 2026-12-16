// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { importPeople } from "./people-directory.fixture";
import { SETUP_DEPARTMENT, tenantWithExecutive } from "./setup-flows";
import { go, registerEmployee } from "./flows";
import { expectStable, forgetResize } from "./stability";

test.beforeAll(() => loadCatalog("ko"));

const PEOPLE = 320;

// The list's box reaches the foot of the window: its own foot sits on the status bar, never mid-screen. With `to` the
// box's bottom is the list's foot (which rises above a docked receipt), else the grid's.
async function fillsHeight(page: Page, context: string, to: "grid" | "foot" = "grid") {
  const gap = await page.evaluate((to) => {
    const box = document.querySelector(to === "grid" ? '[role="grid"]' : '[data-pattern="list-record"] footer')!.getBoundingClientRect();
    const bar = document.querySelector('footer[data-surface="chrome"]')?.getBoundingClientRect();
    return (bar ? bar.top : innerHeight) - box.bottom;
  }, to);
  // Room for the list's own foot (one summary line) and nothing more.
  expect(gap, `${context}: space under the list`).toBeLessThanOrEqual(to === "grid" ? 48 : 8);
}

// Every employee number drawn whole: a clipped one reads as another number.
async function numbersWhole(page: Page, context: string) {
  const clipped = await page.getByRole("grid", { name: t("people.table"), exact: true }).locator('[role="rowheader"] .code').evaluateAll(cells =>
    cells.filter(cell => cell.scrollWidth > cell.clientWidth + 1 || cell.closest('[role="rowheader"]')!.scrollWidth > cell.closest('[role="rowheader"]')!.clientWidth + 1).map(cell => cell.textContent));
  expect(clipped, `${context}: clipped employee numbers`).toEqual([]);
}

test("the people list reads on by itself past the first page, fills the window and keeps every number whole", { tag: "@hr" }, async ({ browser }) => {
  test.setTimeout(600_000);
  const { admin } = await tenantWithExecutive(browser, "rostercont", "Continuous Roster Inc");
  await importPeople(admin, PEOPLE);
  const cursors: string[] = [];
  admin.on("request", r => {
    const url = new URL(r.url());
    if (url.pathname === "/api/v1/employees" && url.searchParams.has("cursor")) cursors.push(url.searchParams.get("cursor")!);
  });
  await admin.setViewportSize({ width: 1440, height: 900 });
  await forgetResize(admin);
  await go(admin, "/people");
  const grid = admin.getByRole("grid", { name: t("people.table"), exact: true });
  const indexBar = admin.getByRole("region", { name: t("people.index.label"), exact: true });
  await expect(indexBar.getByText(t("people.index.total", { total: PEOPLE }), { exact: true })).toBeVisible();
  // No paging chrome: the readout is the total alone, and there is no pager.
  await expect(indexBar.getByRole("button"), "the index bar's only buttons are its fourteen letters").toHaveCount(14);
  // The screen readers' count is the filter's, from the first page on.
  await expect(grid).toHaveAttribute("aria-rowcount", String(PEOPLE + 1));
  // Idle moments read the rest without a scroll: 320 people are four pages of 100.
  await expect.poll(() => new Set(cursors).size, { timeout: 30_000 }).toBe(3);
  await expectStable(admin, "people list after idle read-ahead");
  await fillsHeight(admin, "1440");
  await numbersWhole(admin, "1440");

  // Scrolled to the end, the last person is there at once: nothing more to wait for.
  await grid.evaluate(el => { el.scrollTop = el.scrollHeight; });
  await expect(grid.getByRole("rowheader", { name: `D-0${PEOPLE}`, exact: true })).toBeVisible();
  await expect(grid.getByRole("row").last()).toHaveAttribute("aria-rowindex", String(PEOPLE + 1));
  expect(await grid.getByRole("row").count(), "rows in the DOM stay virtualized").toBeLessThan(80);

  for (const [width, height] of [[1440, 900], [1280, 800]] as const) {
    await admin.setViewportSize({ width, height });
    await forgetResize(admin);
    await grid.evaluate(el => { el.scrollTop = 0; });
    await fillsHeight(admin, `${width}`);
    // A ticked row brings the selection bar; the list still reaches the foot.
    const box = grid.getByRole("row").nth(1).locator("label", { has: admin.getByRole("checkbox") });
    await box.click();
    await expect(admin.getByRole("button", { name: t("uiLongTable.selection.clear"), exact: true })).toBeVisible();
    await fillsHeight(admin, `${width} with the selection bar`);
    await admin.getByRole("button", { name: t("uiLongTable.selection.clear"), exact: true }).click();
    // The record pane open narrows the list: the numbers stay whole.
    await grid.getByRole("rowheader").first().click();
    await expect(admin.getByRole("complementary", { name: t("people.panel"), exact: true })).toBeVisible();
    await numbersWhole(admin, `${width} with the record open`);
    await fillsHeight(admin, `${width} with the record open`);
    await admin.keyboard.press("Escape");
    await test.info().attach(`people-${width}`, { body: await admin.screenshot(), contentType: "image/png" });
  }
  await expectStable(admin, "people list after resizes");

  // A registration's receipt stays docked at the foot with its undo: it floats over the list, which still fills the window.
  await registerEmployee(admin, { name: "Receipt Kept", unit: SETUP_DEPARTMENT });
  await admin.setViewportSize({ width: 1440, height: 900 });
  await go(admin, "/people");
  await expect(admin.locator("[data-status-dock]")).toContainText("Receipt Kept");
  await fillsHeight(admin, "1440 with a receipt docked", "foot");
  // The list's foot rises above the floating dock: its summary line and the rail's reset stay uncovered.
  const covered = await admin.evaluate(() => {
    const dock = document.querySelector("[data-status-dock] > *")!.getBoundingClientRect();
    const overlaps = (r: DOMRect) => r.width > 0 && r.left < dock.right && r.right > dock.left && r.top < dock.bottom && r.bottom > dock.top;
    const main = document.querySelector("#main")!;
    const feet = [...main.querySelectorAll('[data-pattern="list-record"] footer > *, [data-pattern="list-record"] nav button')];
    return feet.filter(el => overlaps(el.getBoundingClientRect())).map(el => el.textContent?.trim().slice(0, 40));
  });
  expect(covered, "controls and summary under the dock").toEqual([]);
  await admin.context().close();
});
