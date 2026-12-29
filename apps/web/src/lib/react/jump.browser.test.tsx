// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as element } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "jump-test",
    readySelector: "#s3",
    viewport: { width: 1440, height: 900 },
    // A department's panel (its headings take the cursor) and a record's sections (the section itself does), each longer than its view.
    moduleCode: `
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { PanelShell, Sec } from '/apps/web/src/reference/org/ui/panel-shell.tsx';
      import { RecordSection } from '/apps/web/src/ui/record/record-section.tsx';
      import { SecNav } from '/apps/web/src/ui/record/sec-nav.tsx';
      import { jumpTo } from '/apps/web/src/lib/react/announce.ts';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      const tall = n => h('div', { style: { height: 700 } }, h('input', { 'aria-label': 'Inside ' + n }));
      const ids = ['1', '2', '3'];
      createRoot(document.getElementById('root')).render(h('main', { style: { display: 'grid', gridTemplateColumns: '1fr 1fr' } },
        h('div', { 'data-view': 'panel', style: { height: 600, overflow: 'auto' } }, h(PanelShell, { crumb: ['HQ'], icon: null, title: 'Unit', anchors: ids.map(n => ({ id: 'p' + n, label: 'Go ' + n })), onClose: () => {} },
          ids.map(n => h(Sec, { key: n, id: 'p' + n, title: 'Part ' + n }, tall(n))))),
        h('div', { 'data-view': 'record', style: { height: 600, overflow: 'auto' } }, h(SecNav, { items: ids.map(n => ({ id: 's' + n, no: Number(n), title: 'Section ' + n })), current: 's1', onJump: jumpTo }),
          ids.map(n => h(RecordSection, { key: n, id: 's' + n, title: 'Section ' + n }, tall('of ' + n))))));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

test.each([
  ["a department's panel", "panel", "Go 2", "#p2-h", "Inside 2"],
  ["a record", "record", "Section 2", "#s2", "Inside of 2"],
])("a jump in %s takes the cursor along and shows the top of its section", async (_, view, name, holds, next) => {
  const { page } = mounted;
  const box = page.locator(`[data-view="${view}"]`);
  await box.getByRole(view === "panel" ? "button" : "link", { name }).press("Enter");
  await element(page.locator(holds)).toBeFocused();
  // Its first lines are in view, not only its edge at the foot.
  await element.poll(() => page.locator(holds).evaluate((el, id) => {
    const scroller = el.closest<HTMLElement>("aside, [data-view]")!;
    const port = scroller.scrollHeight > scroller.clientHeight ? scroller : el.closest<HTMLElement>("[data-view]")!;
    return Math.round(document.getElementById(id)!.getBoundingClientRect().top - port.getBoundingClientRect().top);
  }, `${holds.slice(1, 3)}`)).toBeLessThan(160);
  // The next Tab goes on inside the section.
  await page.keyboard.press("Tab");
  await element(page.getByRole("textbox", { name: next, exact: true })).toBeFocused();
});
