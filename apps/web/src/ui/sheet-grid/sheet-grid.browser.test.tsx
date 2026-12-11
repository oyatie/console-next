// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

// A choice column saves what was typed unless an option was picked (arrows or a click) or the text is an option, case
// and spaces aside; a listed column, which takes nothing but its options, still takes the first one typing narrows to.
let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "sheet-grid-choice-test",
    lang: "en",
    readySelector: '[role="grid"]',
    viewport: { width: 1280, height: 800 },
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { SheetGrid } from '/apps/web/src/ui/sheet-grid/sheet-grid.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('en');
      const columns = [
        { key: 'unit', header: 'Unit', options: ['DevOps', 'Ops', 'Seoul Head Office'], cell: (row, r) => ({ label: 'Unit ' + (r + 1), value: row.unit }) },
        { key: 'sex', header: 'Sex', options: ['Male', 'Female'], listed: true, cell: (row, r) => ({ label: 'Sex ' + (r + 1), value: row.sex }) },
      ];
      function Harness() {
        const [rows, setRows] = useState(() => Array.from({ length: 10 }, (_, i) => ({ id: 'r' + i, unit: i === 3 ? 'Night Shift' : i === 9 ? 'Ops' : '', sex: '' })));
        return h(SheetGrid, {
          rows, rowKey: (row) => row.id, columns, leading: [], rowHeader: '#', label: 'Choices',
          tail: { header: 'Status', cell: () => ({ tone: 'same', content: '' }) },
          parsePaste: (text) => text.split('\\n').map((line) => line.split('\\t')),
          onCell: (row, c, text) => setRows((all) => all.map((x) => (x.id === row.id ? { ...x, [columns[c].key]: text } : x))),
        });
      }
      createRoot(document.getElementById('root')).render(h('main', null, h(Harness)));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

const cell = (r: number, c: number) => mounted.page.locator(`#grid-${r}-${c}`);
async function enter(r: number, c: number, text: string, ...keys: string[]) {
  await cell(r, c).click();
  await mounted.page.keyboard.type(text);
  for (const key of keys) await mounted.page.keyboard.press(key);
}

test("text a longer option contains is saved as typed", async () => {
  await enter(0, 0, "Seoul", "Enter");
  await expect(cell(0, 0)).toHaveText("Seoul");
});

test("text that is an option, case and spaces aside, saves that option rather than the first that contains it", async () => {
  await enter(1, 0, "Ops", "Enter");
  await expect(cell(1, 0)).toHaveText("Ops");
  await enter(2, 0, " o PS", "Enter");
  await expect(cell(2, 0)).toHaveText("Ops");
});

test("a cell opened and left untouched keeps what it holds, an unlisted name or nothing", async () => {
  await cell(3, 0).click();
  await mounted.page.keyboard.press("Enter");
  await expect(cell(3, 0)).toHaveAttribute("data-editing", "true");
  await mounted.page.keyboard.press("Enter");
  await expect(cell(3, 0)).toHaveText("Night Shift");
  await cell(4, 0).click();
  await mounted.page.keyboard.press("Enter");
  await mounted.page.keyboard.press("Tab");
  await expect(cell(4, 0)).toHaveText("");
});

test("nothing is offered as chosen until an arrow picks it, and Enter saves the pick", async () => {
  await enter(5, 0, "Op");
  await expect(cell(5, 0).getByRole("option")).toHaveCount(2);
  await expect(cell(5, 0).locator('[role="option"][aria-selected="true"]')).toHaveCount(0);
  await expect(cell(5, 0).getByRole("combobox")).not.toHaveAttribute("aria-activedescendant");
  await mounted.page.keyboard.press("ArrowDown");
  await expect(cell(5, 0).getByRole("option", { selected: true })).toHaveText("DevOps");
  await mounted.page.keyboard.press("Enter");
  await expect(cell(5, 0)).toHaveText("DevOps");
});

test("a click on an option saves it, not the text typed before it", async () => {
  await enter(6, 0, "Op");
  await cell(6, 0).getByRole("option", { name: "DevOps" }).click();
  await expect(cell(6, 0)).toHaveText("DevOps");
  await expect(cell(6, 0)).not.toHaveAttribute("data-editing", "true");
  await expect(cell(6, 0).locator("input")).toBeFocused();
});

test("a listed column takes the option the text matches, else the first it narrows to", async () => {
  await enter(7, 1, "male", "Enter");
  await expect(cell(7, 1)).toHaveText("Male");
  await enter(8, 1, "fe", "Enter");
  await expect(cell(8, 1)).toHaveText("Female");
});

test("a cell that holds an option opens on it, Enter keeps it, and the arrows move on from it", async () => {
  await cell(9, 0).click();
  await mounted.page.keyboard.press("Enter");
  await expect(cell(9, 0).getByRole("option", { selected: true })).toHaveText("Ops");
  await mounted.page.keyboard.press("Enter");
  await expect(cell(9, 0)).toHaveText("Ops");
  await cell(9, 0).click();
  await mounted.page.keyboard.press("Enter");
  await mounted.page.keyboard.press("ArrowDown");
  await mounted.page.keyboard.press("Enter");
  await expect(cell(9, 0)).toHaveText("Seoul Head Office");
});
