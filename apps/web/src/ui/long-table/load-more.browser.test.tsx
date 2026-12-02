// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as dom } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
  mounted = await mountBrowserModule({
    slug: "long-table-load-more-test",
    readySelector: "[data-row-id=E-0001]",
    lang: "en",
    viewport: { width: 1280, height: 720 },
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { i18n, loadCatalog } from '@console/i18n';
      import { LongTable } from '/apps/web/src/ui/long-table/long-table.tsx';
      await loadCatalog('en');
      i18n.set('en');
      document.documentElement.dataset.experience = 'console';
      const TOTAL = 3002, PAGE = 100;
      const all = Array.from({ length: TOTAL }, (_, i) => ({ id: 'E-' + String(i + 1).padStart(4, '0'), name: 'Person ' + (i + 1) }));
      const columns = [
        { id: 'no', header: 'Number', rowHeader: true, cell: r => r.id, width: 120 },
        { id: 'name', header: 'Name', cell: r => r.name },
      ];
      // A caller's infinite query, paced by the test: the table asks at its end, the read starts, then the page lands.
      window.asked = 0;
      function Page() {
        const [pages, setPages] = useState(1);
        const [loading, setLoading] = useState(false);
        window.start = () => setLoading(true);
        window.land = () => { setPages(n => n + 1); setLoading(false); };
        const rows = all.slice(0, pages * PAGE);
        return h('main', null,
          h(LongTable, { label: 'People', columns, rows, rowId: r => r.id, total: TOTAL, density: 'compact', empty: null,
            hasMore: rows.length < TOTAL, loadingMore: loading, onLoadMore: () => { window.asked++; } }),
          // What a screen draws under its table: a page's foot, a next section.
          h('p', { 'data-under': '' }, 'Under the table'));
      }
      createRoot(document.getElementById('root')).render(h(Page));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

type Win = Window & { asked: number; start: () => void; land: () => void; __snap?: Map<Element, DOMRect> };

/** Records where every element in view stands; inert content (React Aria's load sentinel) is not something a person reads. */
const snapshot = () => {
  const inView = [...document.body.querySelectorAll("*")].filter(el => {
    const r = el.getBoundingClientRect();
    return r.width * r.height > 0 && r.bottom > 0 && r.top < innerHeight && !el.closest("[inert]");
  });
  (window as unknown as Win).__snap = new Map(inView.map(el => [el, el.getBoundingClientRect()]));
};

/** The elements recorded in view that are still drawn and now stand elsewhere. */
const movedSinceSnapshot = async () => {
  await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
  return [...(window as unknown as Win).__snap!].filter(([el, r]) => {
    if (!el.isConnected) return false;
    const now = el.getBoundingClientRect();
    return Math.abs(now.top - r.top) >= 1 || Math.abs(now.left - r.left) >= 1;
  }).map(([el, r]) => `${el.tagName.toLowerCase()}${el.getAttribute("role") ? `[role=${el.getAttribute("role")}]` : ""} 「${el.textContent?.trim().slice(0, 20)}」 ${Math.round(r.top)} → ${Math.round(el.getBoundingClientRect().top)}`);
};

// The roster's 3,000-person journey reaches the end of what is loaded and waits on the next page. On a loaded runner
// that page landed over half a second after the last scroll, and the loading row at the grid's foot was pushed out of
// view: a 1024×32 block, 0.0356 of the screen. Nothing in view may move when the read starts or when the page lands.
test("a page asked for at the grid's end moves nothing in view, when its read starts or when it lands", async () => {
  const { page } = mounted;
  const grid = page.getByRole("grid");
  await grid.evaluate(el => (el.scrollTop = el.scrollHeight));
  await page.waitForFunction(() => (window as unknown as Win).asked > 0);

  await page.evaluate(snapshot);
  await page.evaluate(() => (window as unknown as Win).start());
  const note = page.getByText(t("uiLongTable.loadingMore"), { exact: true });
  await dom(note).toBeVisible();
  expect(await page.evaluate(movedSinceSnapshot)).toEqual([]);

  // Held at the end, still, for longer than a scroll counts as the cause of what moves inside the grid.
  await grid.evaluate(el => (el.scrollTop = el.scrollHeight));
  await page.waitForTimeout(700);
  await page.evaluate(snapshot);
  const shifts = await page.evaluate(async () => {
    const values: number[] = [];
    const layoutShifts = PerformanceObserver.supportedEntryTypes.includes("layout-shift");
    const observer = new PerformanceObserver(list => list.getEntries().forEach(e => values.push((e as PerformanceEntry & { value: number }).value)));
    if (layoutShifts) observer.observe({ type: "layout-shift" });
    (window as unknown as Win).land();
    await new Promise(r => setTimeout(r, 300));
    observer.disconnect();
    return layoutShifts ? values.reduce((a, b) => a + b, 0) : 0;
  });
  expect(await page.evaluate(movedSinceSnapshot)).toEqual([]);
  // Chromium's own measure agrees (Firefox has none): no score at all, not merely under the journeys' budget.
  expect(shifts).toBe(0);
  await dom(note).toHaveCount(0);
  await grid.evaluate(el => (el.scrollTop = el.scrollHeight));
  await dom(grid.locator("[data-row-id=E-0200]")).toBeVisible();
});

/** Whether the note's text is drawn inside the grid's visible area (the text's own box: a cell may draw no box of its own). */
const noteInView = (el: Element) => {
  const range = document.createRange();
  range.selectNodeContents(el);
  const text = range.getBoundingClientRect();
  const grid = document.querySelector("[role=grid]")!.getBoundingClientRect();
  return text.height > 0 && text.bottom > grid.top && text.top < grid.bottom && text.top < innerHeight;
};

// React Aria asks for the next page a screen before the end. A person still reading the rows above it sees no note
// over them: the note stands at the end of what is loaded, and shows once they reach it.
test("a page asked for before the grid's end draws its note at the end, not over the rows in view", async () => {
  const { page } = mounted;
  const grid = page.getByRole("grid");
  // From the top, so the sentinel enters React Aria's margin (a screen below the grid) and the next page is asked for.
  await grid.evaluate(el => (el.scrollTop = 0));
  await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
  const asked = await page.evaluate(() => (window as unknown as Win).asked);
  await grid.evaluate(el => (el.scrollTop = el.scrollHeight - el.clientHeight * 1.5));
  await page.waitForFunction(n => (window as unknown as Win).asked > n, asked);
  await page.evaluate(() => (window as unknown as Win).start());
  // In the grid, where the screens' checks look for it (a next page asked for while a filtered read is held).
  const note = grid.getByText(t("uiLongTable.loadingMore"), { exact: true });
  await dom(note).toHaveCount(1);
  expect(await note.evaluate(noteInView)).toBe(false);

  await grid.evaluate(el => (el.scrollTop = el.scrollHeight));
  await dom.poll(() => note.evaluate(noteInView)).toBe(true);
  await page.evaluate(() => (window as unknown as Win).land());
  await dom(note).toHaveCount(0);
});
