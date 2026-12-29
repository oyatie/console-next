// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { afterAll, beforeAll, beforeEach, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

// Two departments that differ only at their end and one longer than a phone is wide, in a sheet that fills its box exactly.
const units = ["Support, Personnel", "Support, Accounts"], long = "Management and Health Division, Personnel and Accounts";
let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "choice-list-test",
    lang: "en",
    readySelector: '[role="grid"]',
    viewport: { width: 820, height: 600 },
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { SheetGrid } from '/apps/web/src/ui/sheet-grid/sheet-grid.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('en');
      const columns = Array.from({ length: 7 }, (_, c) => ({ key: 'c' + c, header: 'Unit ' + c, options: ${JSON.stringify([...units, long])}, cell: (row, r) => ({ label: 'Unit ' + c + ', row ' + r, value: row['c' + c] ?? '' }) }));
      function Harness() {
        const [rows, setRows] = useState(() => [0, 1, 2, 3].map((id) => ({ id: String(id) })));
        window.reset = (count) => setRows(Array.from({ length: count }, (_, i) => ({ id: i + '-' + Math.random() })));
        return h('div', { id: 'box', style: { overflow: 'auto', containerType: 'inline-size' } }, h(SheetGrid, {
          rows, rowKey: (row) => row.id, columns, leading: [{ key: 'name', header: 'Name', cell: () => 'Kim' }], rowHeader: '#', label: 'Units',
          tail: { header: 'Status', cell: () => ({ tone: 'same', content: '' }) },
          parsePaste: (text) => [[text]],
          onCell: (row, column, text) => setRows((all) => all.map((x) => (x.id === row.id ? { ...x, [column]: text } : x))),
        }));
      }
      createRoot(document.getElementById('root')).render(h('main', null, h(Harness)));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

const cell = (r: number, c: number) => mounted.page.locator(`#grid-${r}-${c}`);
/** The sheet at this width, once its rows have the height they have there: a phone's are taller. */
async function size(width: number) {
  await mounted.page.setViewportSize({ width, height: 600 });
  await expect.poll(() => cell(0, 0).evaluate((e) => Math.round(e.getBoundingClientRect().height))).toBe(width < 600 ? 48 : 28);
}
const reset = (rows: number) => mounted.page.evaluate((count) => (window as unknown as { reset: (rows: number) => void }).reset(count), rows);
/** The option and its place are on the screen from end to end, in the box and beside the pinned columns, with nothing painted over them. */
const read = (r: number, c: number) => cell(r, c).getByRole("listbox").evaluate((list) => {
  const at = list.getBoundingClientRect(), box = document.getElementById("box")!.getBoundingClientRect(), open = list.parentElement!.getBoundingClientRect();
  const pinned = Math.max(box.left, ...[...list.parentElement!.parentElement!.children].filter((e) => getComputedStyle(e).position === "sticky").map((e) => e.getBoundingClientRect().right));
  const covered = [[at.left + 3, at.top + 3], [at.right - 3, at.top + 3], [at.left + 3, at.bottom - 3], [at.right - 3, at.bottom - 3]].filter(([x, y]) => !list.contains(document.elementFromPoint(x!, y!))).length;
  const lines = new Set([...list.querySelector("[role=option]:not(.sr-only)")!.getClientRects()].map(({ top }) => Math.round(top))).size;
  return { lines, covered, inside: at.left >= pinned - 1 && at.right <= box.right + 1, side: at.top >= open.bottom - 1 ? "below" : at.bottom <= open.top + 1 ? "above" : "over" };
});
/** Where everything of the sheet stands and how far it scrolls. */
const places = () => mounted.page.evaluate(() => {
  const box = document.getElementById("box")!;
  return [box.scrollWidth, box.scrollHeight, box.clientWidth, box.clientHeight, ...[...document.querySelectorAll("[role=columnheader], [role=gridcell]")].flatMap((e) => [e.getBoundingClientRect().left, e.getBoundingClientRect().top])];
});

beforeEach(async () => {
  // A cell left open would keep its row in the list.
  await mounted.page.keyboard.press("Escape");
  await reset(4);
});

test.each([[820, 0], [820, 6], [390, 0], [390, 6]])("two options that differ only at their end are read whole with their place, and nothing moves, at %d px in column %d", async (width, c) => {
  const { page } = mounted;
  await size(width);
  await cell(1, c).click();
  const before = await places();
  await page.keyboard.type("Sup");
  for (const [n, unit] of units.entries()) {
    await page.keyboard.press("ArrowDown");
    await expect(cell(1, c).getByRole("option", { selected: true })).toHaveText(unit);
    await expect(cell(1, c).getByRole("listbox")).toContainText(`${n + 1}/2`);
    expect(await read(1, c)).toEqual({ lines: 1, covered: 0, inside: true, side: "below" });
    expect(await places()).toEqual(before);
  }
  await page.keyboard.type("x");
  await expect(cell(1, c).getByRole("listbox")).toHaveCount(0);
  await page.keyboard.press("Backspace");
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await expect(cell(1, c)).toHaveText(units[1]!);
});

test.each([4, 1])("in the last row of %d, where the sheet ends, the option stands above its cell", async (rows) => {
  const { page } = mounted;
  await size(820);
  await reset(rows);
  await cell(rows - 1, 2).click();
  const before = await places();
  await page.keyboard.type("Sup");
  await page.keyboard.press("ArrowDown");
  expect(await read(rows - 1, 2)).toEqual({ lines: 1, covered: 0, inside: true, side: "above" });
  expect(await places()).toEqual(before);
});

test("an option longer than a phone is wide goes on in the next line", async () => {
  const { page } = mounted;
  await size(390);
  await cell(1, 1).click();
  await page.keyboard.type("Man");
  await expect(cell(1, 1).getByRole("option")).toHaveText(long);
  // How many lines it takes depends on the system's fonts.
  const { lines, ...place } = await read(1, 1);
  expect(lines).toBeGreaterThan(1);
  expect(lines).toBeLessThan(5);
  expect(place).toEqual({ covered: 0, inside: true, side: "below" });
});

test.each([390, 820])("a press anywhere on the option picks it, and a press beside it is for the cell there, at %d px", async (width) => {
  const { page } = mounted;
  await size(width);
  const type = async (r: number) => {
    await cell(r, 0).click();
    await page.keyboard.type("Sup");
    const at = (await cell(r, 0).getByRole("listbox").boundingBox())!;
    return { middle: at.y + at.height / 2, left: at.x, right: at.x + at.width };
  };
  const first = await type(0);
  await page.mouse.click(first.right - 5, first.middle);
  await expect(cell(0, 0)).toHaveText(units[0]!);
  await expect(cell(0, 0).locator("input")).toBeFocused();
  // Its edge, where nothing is written.
  const second = await type(1);
  await page.mouse.click(second.left + 0.5, second.middle);
  await expect(cell(1, 0)).toHaveText(units[0]!);

  const next = await type(2), beside = [next.right + 3, next.middle] as const;
  const under = await page.evaluate(([x, y]) => document.elementFromPoint(x!, y!)!.closest("[role=gridcell]")!.id, beside);
  expect(under).toMatch(/^grid-3-/);
  await page.mouse.click(...beside);
  await expect(page.locator(`#${under} input`)).toBeFocused();
  await expect(cell(2, 0)).toHaveText("Sup");
});
