// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import type { MountedGallery } from "../../lib/gallery-browser-test";
import { expectFitsViewport, expectPatternMatrixClean, openPatternFixture, setConsoleViewport } from "./pattern-browser-helpers";

let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await openPatternFixture("month-grid");
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test("MonthGrid pattern passes WCAG 2.2 AA matrix, aligns sticky lead flush at 390px, wraps 6-tile StatRow, and manages dock pane", async () => {
  const { page } = mounted;
  await expectPatternMatrixClean(page);

  await expectFitsViewport(page, 390);
  const leadGap = await page.locator('[role="grid"]').first().evaluate(grid => {
    const box = grid.parentElement!.getBoundingClientRect();
    const firstLead = grid.querySelector("tbody th[data-first]")!.getBoundingClientRect();
    return firstLead.left - box.left;
  });
  expect(leadGap).toBeLessThanOrEqual(2);

  const statBox = await page.locator("dl[aria-label]").evaluate(el => {
    const items = [...el.children].map(c => c.getBoundingClientRect());
    return {
      overflow: el.scrollWidth - el.clientWidth,
      rows: new Set(items.map(r => Math.round(r.top))).size,
    };
  });
  expect(statBox.overflow).toBeLessThanOrEqual(0);
  expect(statBox.rows).toBe(3);

  await setConsoleViewport(page, 1440, 900);
  const periodLabel = page.locator('[data-variant="boxed"] strong');
  const before = await periodLabel.innerText();
  await page.locator('[data-variant="boxed"] button').first().click();
  expect(await periodLabel.innerText()).not.toBe(before);

  await page.locator('tbody tr[data-id="10516"]').click();
  await page.locator('[data-pane="record"]').waitFor();
  expect(await page.locator('[data-pane="record"]').count()).toBe(1);
  await page.getByRole("complementary").getByRole("button").first().focus();
  await page.keyboard.press("Escape");
  expect(await page.locator('[data-pane="record"]').count()).toBe(0);
}, 45_000);

test("notes above the grid and the bottom panel leave the grid rows to click below its head on a short desktop window", async () => {
  const { page } = mounted;
  await setConsoleViewport(page, 1280, 720);
  const grid = page.locator('[role="grid"]').first();
  // A save receipt and a paste status sit above the grid in the main column, under a two-line summary band.
  await grid.evaluate(el => {
    const main = el.closest<HTMLElement>("[data-pane-grid] > div > div")!;
    const wrap = [...main.children].find(child => child.contains(el))!;
    const note = document.createElement("div");
    note.style.height = "330px";
    main.insertBefore(note, wrap);
  });
  const layout = await grid.evaluate(el => {
    const box = el.parentElement!, main = el.closest<HTMLElement>("[data-pane-grid] > div > div")!;
    const head = el.querySelector("thead")!, row = el.querySelector<HTMLElement>("tbody tr:last-child")!;
    row.scrollIntoView({ block: "end" });
    const r = row.getBoundingClientRect();
    return {
      body: box.clientHeight - head.offsetHeight,
      row: row.offsetHeight,
      clipped: main.scrollHeight - main.clientHeight,
      hit: row.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)),
    };
  });
  expect(layout.body).toBeGreaterThanOrEqual(layout.row);
  expect(layout.clipped).toBeLessThanOrEqual(1);
  expect(layout.hit).toBe(true);
}, 45_000);

test.each([1280, 900])("a panel below the grid that is longer than its share scrolls to its end at %i px, with nothing to press in it", async width => {
  const { page } = mounted;
  await setConsoleViewport(page, width, 720);
  const last = await page.locator("[data-pane-grid]").first().evaluateHandle(grid => {
    const panel = grid.querySelector<HTMLElement>(":scope > div > div:last-child > div")!;
    const lines = Array.from({ length: 40 }, (_, i) => Object.assign(document.createElement("div"), { textContent: `line ${i}` }));
    panel.replaceChildren(...lines);
    panel.scrollTop = 0;
    lines[0]!.scrollIntoView({ block: "nearest" });
    return lines.at(-1)!;
  });
  // The keyboard scrolls only what can take the focus.
  expect(await last.evaluate(line => line.parentElement!.tabIndex)).toBe(0);
  const reached = () => last.evaluate(line => { const r = line.getBoundingClientRect(); return line === document.elementFromPoint(r.left + 5, r.top + r.height / 2); });
  expect(await reached()).toBe(false);
  const first = await last.evaluate(line => { const r = line.parentElement!.firstElementChild!.getBoundingClientRect(); return { x: r.left + 5, y: r.top + r.height / 2 }; });
  await page.mouse.move(first.x, first.y);
  await page.mouse.wheel(0, 5000);
  await expect.poll(reached).toBe(true);
}, 45_000);
