// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

// The same record in a 220 px rail and in a wide pane, at a desktop viewport.
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "timeline-narrow-test",
    readySelector: "[data-lanes-ready]",
    viewport: { width: 1440, height: 900 },
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { fmtDateTime, fmtRecordTime } from '@console/i18n/format';
      import { TimelineLanes } from '/apps/web/src/ui/timeline-lanes/timeline-lanes.tsx';
      await loadCatalog('ko');
      const at = '2026-11-05T01:00:00Z';
      window.expected = { short: fmtRecordTime(at), full: fmtDateTime(at) };
      const items = [{ key: '1', at, title: 'Kim withdrew the org change',
        detail: 'Withdrawn because the reorganisation plan changed and it will be drafted again' }];
      const column = (id, width) => h('section', { id, style: { width: width + 'px' } }, h(TimelineLanes, { items }));
      createRoot(document.getElementById('root')).render(h('main', { 'data-lanes-ready': '' }, column('rail', 220), column('pane', 900)));
    `,
  });
}, 60_000);
afterAll(async () => {
  await mounted?.close();
});

const layout = (id: string) => mounted.page.evaluate(column => {
  const box = (selector: string) => document.querySelector(`#${column} ${selector}`)!.getBoundingClientRect();
  const detail = document.querySelector(`#${column} li > div:last-child > div:nth-child(2)`)!;
  const time = document.querySelector(`#${column} time`);
  return {
    column: box("ol").width, item: box("li"), date: box("li > div:first-child"), body: box("li > div:last-child"),
    lines: Math.round(detail.getBoundingClientRect().height / parseFloat(getComputedStyle(detail).lineHeight)),
    time: time && { text: time.textContent, title: time.getAttribute("title"), dateTime: time.getAttribute("datetime") },
  };
}, id);

test("in a narrow rail the time sits above the record, whose text takes the rail's width", async () => {
  const rail = await layout("rail");
  expect(rail.date.bottom).toBeLessThanOrEqual(rail.body.top + 1);
  expect(rail.body.width).toBeGreaterThan(rail.column * 0.8);
  // The reason wraps at words over a few lines, never a character a line.
  expect(rail.lines).toBeLessThanOrEqual(4);
});

test("in a wide pane the time keeps its gutter beside the record", async () => {
  const pane = await layout("pane");
  expect(Math.abs(pane.date.top - pane.body.top)).toBeLessThan(2);
  expect(pane.body.left).toBeGreaterThan(pane.date.right);
  expect(pane.lines).toBe(1);
});

test("a recorded time shows short in the gutter and whole in its title", async () => {
  const expected = await mounted.page.evaluate(() => (window as unknown as { expected: { short: string; full: string } }).expected);
  for (const column of ["rail", "pane"]) {
    expect((await layout(column)).time).toEqual({ text: expected.short, title: expected.full, dateTime: "2026-11-05T01:00:00Z" });
  }
});
