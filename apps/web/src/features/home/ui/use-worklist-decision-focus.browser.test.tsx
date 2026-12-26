// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "worklist-decision-focus-test",
    viewport: { width: 900, height: 600 },
    readySelector: '[data-id="a"]',
    moduleCode: `
      import React, { useRef, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { useWorklistDecisionFocus } from '/apps/web/src/features/home/ui/use-worklist-decision-focus.ts';
      function Harness() {
        const surfaceRef = useRef(null);
        const [read, setRead] = useState({ ids: ['a', 'b', 'c'], at: 1 });
        window.setRead = setRead;
        const { onItemDecided } = useWorklistDecisionFocus({ surfaceRef, visibleRows: read.ids.map(id => ({ id })), selectedItem: undefined, sel: undefined, select: () => {}, removed: false, dataUpdatedAt: read.at, isFetching: false, titleId: 'title' });
        window.decided = onItemDecided;
        return React.createElement('div', { ref: surfaceRef }, React.createElement('table', null, React.createElement('tbody', null, read.ids.map(id =>
          React.createElement('tr', { key: id, 'data-id': id, tabIndex: 0 }, React.createElement('td', null, id))))));
      }
      createRoot(document.getElementById('root')).render(React.createElement(Harness));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

const run = (code: string) => mounted.page.evaluate(code);
const focused = () => mounted.page.evaluate(() => (document.activeElement as HTMLElement).dataset.id);
const settle = () => mounted.page.evaluate(() => new Promise<void>(done => requestAnimationFrame(() => requestAnimationFrame(() => done()))));

test("a decision told of after the read that dropped its row focuses the row now in its place, once", async () => {
  await run("setRead({ ids: ['a', 'c'], at: 2 })");
  await settle();
  await run("decided('b')");
  await expect.poll(focused).toBe("c");
  // The next read is not about that decision: focus stays where the person has put it.
  await settle();
  await run("document.querySelector('[data-id=a]').focus()");
  await run("setRead({ ids: ['a', 'c'], at: 3 })");
  await settle();
  expect(await focused()).toBe("a");
});

test("a decision told of before the read that drops its row focuses the row that takes its place", async () => {
  await run("setRead({ ids: ['a', 'b', 'c'], at: 4 })");
  await settle();
  // The button that decided has left with the row's actions: nothing holds the focus.
  await run("document.activeElement.blur()");
  await run("decided('b')");
  await expect.poll(focused).toBe("b");
  await settle();
  await run("setRead({ ids: ['a', 'c'], at: 5 })");
  await expect.poll(focused).toBe("c");
});

test("a decision whose row stays does not take the focus back from where the person has gone", async () => {
  await run("setRead({ ids: ['a', 'b', 'c'], at: 6 })");
  await settle();
  await run("document.activeElement.blur()");
  await run("decided('b')");
  await expect.poll(focused).toBe("b");
  await run("document.querySelector('[data-id=a]').focus()");
  await run("setRead({ ids: ['a', 'b', 'c'], at: 7 })");
  await settle();
  expect(await focused()).toBe("a");
});
