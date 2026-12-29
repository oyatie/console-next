// SPDX-License-Identifier: LicenseRef-Proprietary
// Coming to a table just opened, with nothing chosen: by a press far down its rows, and by key.
import { expect as element, type Browser, type Page } from "@playwright/test";
import type { ViteDevServer } from "vite";
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { e2eBrowser } from "../../../../../e2e/browser";
import { browserEngine, openBrowserTestPage, pressEscapeIn } from "../../lib/browser-test";
import { pickerTestServer } from "../server-picker/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  // As the attendance month draws it: the name is a link, and the button beside it keeps its press from the row.
  server = await pickerTestServer("person-day-grid-press", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { loadCatalog } from '@console/i18n';
    import { PersonDayGrid } from '/apps/web/src/ui/person-day-grid/person-day-grid.tsx';
    import { Sheet } from '/apps/web/src/ui/sheet/sheet.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('en');
    const rows = Array.from({ length: 60 }, (_, i) => 'Person ' + (i + 1));
    function App() {
      const [range, setRange] = useState(null), [opened, setOpened] = useState(''), [plan, setPlan] = useState('');
      return h('main', { tabIndex: -1, style: { display: 'flex', flexDirection: 'column', height: 320 } },
        h(PersonDayGrid, { label: 'October', total: rows.length, rows, rowKey: r => r,
          lead: [
            { key: 'name', header: 'Name', width: 'name', cell: r => h('a', { href: '#', onClick: () => setOpened('Name of ' + r) }, r) },
            { key: 'plan', header: 'Plan', width: 'name', cell: r => h('button', { onPointerDown: e => e.stopPropagation(), onClick: () => setPlan('Plan of ' + r) }, 'Plan ' + r) },
          ],
          days: [{ key: '1', label: 1, sub: 'Thu' }], tail: [{ key: 'total', header: 'Total', width: 'total', cell: r => 'Total ' + r }],
          cell: () => '8', look: () => undefined, describe: r => r + ' day 1', range, onRange: setRange }),
        h('output', null, opened), h(Sheet, { open: plan !== '', title: plan, onClose: () => setPlan(''), consequence: null, actions: null }, 'One field'));
    }
    createRoot(document.getElementById('root')).render(h(App));
  `);
  browser = await browserEngine().launch();
  page = await browser.newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const grid = () => page.getByRole("grid", { name: "October" });
const tab = () => e2eBrowser() === "webkit" ? "Alt+Tab" : "Tab";
const comeByTab = async () => {
  await page.keyboard.press(tab());
  // Firefox may stop at the scrolling box before it.
  if (!await grid().evaluate(el => el === document.activeElement)) await page.keyboard.press(tab());
  await element(grid()).toBeFocused();
};
const chosen = () => grid().locator('td[aria-selected="true"]');
beforeEach(() => openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}person-day-grid-press`, grid().getByRole("link", { name: "Person 1", exact: true })));

/** The table's box, scrolled to its last row, and how far that is. Read two frames on: the rows move a moment after the choice that moves them. */
async function farDown() {
  const box = grid().locator("..");
  await box.evaluate(el => { el.scrollTop = el.scrollHeight; });
  await element(grid().getByText("Total Person 60")).toBeVisible();
  const scrolled = () => box.evaluate(el => new Promise<number>(done => requestAnimationFrame(() => requestAnimationFrame(() => done(el.scrollTop)))));
  return { box, scrolled, top: await scrolled() };
}

test.each([
  ["a name opens it and chooses its row", () => grid().getByRole("link", { name: "Person 60" }), "Name of Person 60", 1],
  ["a total chooses nothing", () => grid().getByText("Total Person 60"), "", 0],
] as const)("the first press on %s, and the rows stay where they are", async (_, target, opened, count) => {
  const { scrolled, top } = await farDown();
  await target().click();
  await element(page.locator("output")).toHaveText(opened);
  expect(await scrolled()).toBe(top);
  // Another program and back: the browser gives the focus back to where it was.
  await page.evaluate(() => { const at = document.activeElement as HTMLElement; at.blur(); at.focus({ preventScroll: true }); });
  expect(await scrolled()).toBe(top);
  await element(chosen()).toHaveCount(count);
});

test("the first press on a button opens its sheet, and the rows are where they were when it closes", async () => {
  const { scrolled, top } = await farDown();
  await grid().getByRole("button", { name: "Plan Person 60" }).click();
  await element(page.getByRole("dialog", { name: "Plan of Person 60" })).toBeVisible();
  await pressEscapeIn(page, page.getByRole("dialog"));
  await element(page.getByRole("dialog")).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => document.activeElement?.tagName)).not.toBe("BODY");
  expect(await scrolled()).toBe(top);
  await element(chosen()).toHaveCount(0);
});

test("coming back by Tab after a press that chose nothing shows the focus, and the first arrow takes the first cell", async () => {
  const { box, scrolled } = await farDown();
  const pictures = async () => {
    const taken: Buffer[] = [];
    for (const top of [0, 400]) {
      await box.evaluate((el, to) => { el.scrollTop = to; }, top);
      await scrolled();
      taken.push(await box.screenshot());
    }
    return taken;
  };
  await grid().getByText("Total Person 60").click();
  await page.mouse.move(0, 0);
  // Not Shift+Tab: from a press Safari and Firefox go to the button of that row.
  await page.locator("main").focus();
  await comeByTab();
  await element(chosen()).toHaveCount(0);
  const focused = await pictures();
  await page.locator("main").focus();
  const left = await pictures();
  expect(focused.map((one, i) => one.equals(left[i]!))).toEqual([false, false]);
  await grid().focus();
  await page.keyboard.press("ArrowDown");
  await element(chosen()).toHaveAttribute("aria-label", "Person 1 day 1");
});

test("Tab lands on the first cell, the arrows go on from there, and coming back lands on the cell that was left", async () => {
  await comeByTab();
  await element(chosen()).toHaveAttribute("aria-label", "Person 1 day 1");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await element(chosen()).toHaveAttribute("aria-label", "Person 3 day 1");
  await page.keyboard.press(`Shift+${tab()}`);
  await element(grid()).not.toBeFocused();
  await page.keyboard.press(tab());
  await element(grid()).toBeFocused();
  await element(chosen()).toHaveAttribute("aria-label", "Person 3 day 1");
});
