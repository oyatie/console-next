// SPDX-License-Identifier: LicenseRef-Proprietary
// A save sent beside a sheet of cells: its answer moves the focus only where nobody typed on, and the sheet does not take it back.
import { expect } from "@playwright/test";
import { afterAll, beforeAll, beforeEach, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

type Save = { reopen: () => void; answer: (out: string) => void; said: string[] };
let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "sheet-grid-save-test", lang: "en", readySelector: '[role="grid"]',
    // Its save moves the focus to the heading, as a page does, and an answer "Gone" takes the second person off the list.
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog } from '@console/i18n'; import '/apps/web/src/app.css';
      import { focusSoon } from '/apps/web/src/lib/react/announce.ts'; import { useCommand } from '/apps/web/src/lib/react/command.ts';
      import { Receipt } from '/apps/web/src/ui/receipt/receipt.tsx';
      import { SheetGrid } from '/apps/web/src/ui/sheet-grid/sheet-grid.tsx';
      await loadCatalog('en');
      const App = () => {
        const [rows, setRows] = useState(['Ann', 'Ben', 'Cho'].map(name => ({ name, job: 'Was' })));
        const [said, setSaid] = useState('');
        const save = useCommand({ run: () => new Promise(done => { window.answer = done; }), onSuccess: out => {
          if (out === 'Gone') setRows(all => all.filter(x => x.name !== 'Ben'));
          focusSoon('title'); setSaid(out);
        } });
        return h('main', null, h('h1', { id: 'title', tabIndex: -1 }, 'Staff list'),
          h('button', { onClick: () => save.mutate() }, 'Save'),
          h(SheetGrid, { rows, rowKey: x => x.name, rowHeader: '#', label: 'People', leading: [{ key: 'name', header: 'Name', cell: x => x.name }],
            tail: { header: 'Status', cell: () => ({ tone: 'same', content: '' }) }, parsePaste: () => [], onPaste: () => undefined,
            columns: [{ key: 'job', header: 'Job', cell: x => ({ label: x.name + ' job', value: x.job }) }],
            onCell: (x, _, text) => { window.said.push(x.name + '=' + text); setRows(all => all.map(y => y.name === x.name ? { ...y, job: text } : y)); } }),
          said && h(Receipt, { state: 'applied', placement: 'docked', message: said, onDismiss: () => setSaid('') }));
      };
      let root;
      window.reopen = () => { window.said = []; root?.unmount(); root = createRoot(document.getElementById('root')); root.render(h(QueryClientProvider, { client: new QueryClient() }, h(App))); };
      window.reopen();
    `,
  });
  mounted.page.setDefaultTimeout(4_000);
}, 60_000);
afterAll(async () => { await mounted?.close(); });
beforeEach(() => mounted.page.evaluate(() => (window as unknown as Save).reopen()));

const cell = (name: string) => mounted.page.getByRole("gridcell", { name: `${name} job`, exact: true });
const press = (name: string) => mounted.page.getByRole("button", { name, exact: true }).click();
const frames = () => mounted.page.evaluate(async () => { for (let i = 0; i < 8; i++) await new Promise(requestAnimationFrame); });
/** The save is answered some frames after it was sent, and whatever moves the focus after it has had its time. */
const answer = async (out = "Saved") => {
  await frames();
  await mounted.page.evaluate((said) => (window as unknown as Save).answer(said), out);
  await expect(mounted.page.getByRole("status").filter({ hasText: out })).toBeVisible();
  await frames();
};
const said = () => mounted.page.evaluate(() => (window as unknown as Save).said);

test("a save beside the sheet leaves the keys with whoever types on in a cell", async () => {
  const { page } = mounted;
  await press("Save");
  await cell("Ben").click();
  await page.keyboard.type("Ch");
  await answer();
  await page.keyboard.type("ef");
  await page.keyboard.press("Enter");
  await expect(cell("Cho").locator("input")).toBeFocused();
  expect(await said()).toEqual(["Ben=Chef"]);
});

test("a save nobody went on from moves the focus where the page says, and the sheet does not take it back", async () => {
  await cell("Ben").click();
  await press("Save");
  await answer();
  await expect(mounted.page.getByRole("heading", { name: "Staff list" })).toBeFocused();
});

test("a save that takes the person whose cell was chosen off the list writes the next letters to nobody", async () => {
  const { page } = mounted;
  await press("Save");
  await cell("Ben").click();
  await answer("Gone");
  await page.keyboard.type("Chef");
  await page.keyboard.press("Enter");
  expect(await said()).toEqual([]);
});
