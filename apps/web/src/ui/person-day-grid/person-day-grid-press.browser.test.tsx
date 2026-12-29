// SPDX-License-Identifier: LicenseRef-Proprietary
// Coming to a table just opened, with nothing chosen: by a press far down its rows, and by key.
import { expect as element, type Browser, type Page } from "@playwright/test";
import type { ViteDevServer } from "vite";
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { e2eBrowser } from "../../../../../e2e/browser";
import { browserEngine, openBrowserTestPage } from "../../lib/browser-test";
import { pickerTestServer } from "../server-picker/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  // As the attendance month draws it: the name is a link, and the button beside it keeps its press from the row.
  server = await pickerTestServer("person-day-grid-press", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { PersonDayGrid } from '/apps/web/src/ui/person-day-grid/person-day-grid.tsx';
    import '/apps/web/src/app.css';
    const rows = Array.from({ length: 60 }, (_, i) => 'Person ' + (i + 1));
    function App() {
      const [range, setRange] = useState(null), [opened, setOpened] = useState('');
      return h('main', { style: { display: 'flex', flexDirection: 'column', height: 320 } },
        h(PersonDayGrid, { label: 'October', total: rows.length, rows, rowKey: r => r,
          lead: [
            { key: 'name', header: 'Name', width: 'name', cell: r => h('a', { href: '#', onClick: () => setOpened('Name of ' + r) }, r) },
            { key: 'plan', header: 'Plan', width: 'name', cell: r => h('button', { onPointerDown: e => e.stopPropagation(), onClick: () => setOpened('Plan of ' + r) }, 'Plan ' + r) },
          ],
          days: [{ key: '1', label: 1, sub: 'Thu' }], tail: [{ key: 'total', header: 'Total', width: 'total', cell: r => 'Total ' + r }],
          cell: () => '8', look: () => undefined, describe: r => r + ' day 1', range, onRange: setRange }),
        h('output', null, opened));
    }
    createRoot(document.getElementById('root')).render(h(App));
  `);
  browser = await browserEngine().launch();
  page = await browser.newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const grid = () => page.getByRole("grid", { name: "October" });
const chosen = () => grid().locator('td[aria-selected="true"]');
beforeEach(() => openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}person-day-grid-press`, grid().getByRole("link", { name: "Person 1", exact: true })));

test.each([
  ["a name opens it and chooses its row", () => grid().getByRole("link", { name: "Person 60" }), "Name of Person 60", 1],
  ["a button in the row is the button's", () => grid().getByRole("button", { name: "Plan Person 60" }), "Plan of Person 60", 0],
  ["a total chooses nothing", () => grid().getByText("Total Person 60"), "", 0],
] as const)("the first press on %s, and the rows stay where they are", async (_, target, opened, count) => {
  const box = grid().locator("..");
  await box.evaluate(el => { el.scrollTop = el.scrollHeight; });
  await element(target()).toBeVisible();
  const top = await box.evaluate(el => el.scrollTop);
  await target().click();
  await element(page.locator("output")).toHaveText(opened);
  expect(await box.evaluate(el => el.scrollTop)).toBe(top);
  await element(chosen()).toHaveCount(count);
});

test("Tab lands on the first cell, the arrows go on from there, and coming back lands on the cell that was left", async () => {
  const tab = e2eBrowser() === "webkit" ? "Alt+Tab" : "Tab";
  // Firefox stops at the scrolling box before it.
  if (e2eBrowser() === "firefox") await page.keyboard.press(tab);
  await page.keyboard.press(tab);
  await element(grid()).toBeFocused();
  await element(chosen()).toHaveAttribute("aria-label", "Person 1 day 1");
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await element(chosen()).toHaveAttribute("aria-label", "Person 3 day 1");
  await page.keyboard.press(`Shift+${tab}`);
  await element(grid()).not.toBeFocused();
  await page.keyboard.press(tab);
  await element(grid()).toBeFocused();
  await element(chosen()).toHaveAttribute("aria-label", "Person 3 day 1");
});
