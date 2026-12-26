// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as browserExpect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, scanWcag22Matrix, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;

// Two sheets whose columns are all as saved, in Console, on a phone. The first leaves out a heading of a field that no
// other column brings, and more headings than are named; its columns are open, as the first sheet to confirm always is.
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "import-saved-sheets-test",
    readySelector: "#import-sheets-saved",
    viewport: { width: 390, height: 844 },
    moduleCode: `
      import React, { useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { SheetsPanel } from '/apps/web/src/features/import/ui/sheets-panel.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      const column = (letter, label, target = null) => ({ column: letter, label, target, source: 'remembered', filled: 2 });
      const sheet = (name, columns, left_out) => ({ name, status: 'needs_mapping', needs_confirmation: true, rows: 2, header_row: 1, columns: [column('A', 'Name', 'name'), ...columns], left_out });
      const others = ['Locker', 'Bus', 'Remark', 'Car', 'Size'].map((label, i) => column('CDEFG'[i], label));
      const sheets = [
        sheet('Staff', [column('B', 'Mobile'), ...others], [{ column: 'B', heading: 'Mobile', catalogue_target: 'phone' }, ...others.map(c => ({ column: c.column, heading: c.label }))]),
        sheet('Site', []),
      ];
      window.confirmed = [];
      const Panel = () => {
        const [mapping, setMapping] = useState({});
        return React.createElement(SheetsPanel, { preview: { sheets, available_targets: ['name', 'phone', 'job'] }, mapping, busy: false, onRemap: m => window.confirmed.push(m), onAnswer: setMapping });
      };
      createRoot(document.getElementById('root')).render(React.createElement('main', { style: { overflowX: 'auto' } }, React.createElement(Panel)));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test("the one click names what it leaves out, and a heading of a known field is taken there in one press", async () => {
  const { page } = mounted;
  const item = (name: string) => page.getByRole("listitem").filter({ hasText: t("importSheet.confirmSaved.item", { name, count: 0 }).split(" ")[0]! });
  const says = (count: number, names: string) => browserExpect(item("Staff")).toContainText(`${t("importSheet.confirmSaved.item", { name: "Staff", count })} · ${t("importSheet.leftOut", { names })}`);
  await says(1, "Mobile, Locker, Bus, Remark");
  await browserExpect(item("Site")).toHaveText(t("importSheet.confirmSaved.item", { name: "Site", count: 1 }));
  expect(await page.locator("main").evaluate(el => el.scrollWidth - el.clientWidth)).toBe(0);

  // The sheet's columns are open below: what is chosen there meanwhile stays, and the answer stands there too.
  const field = (column: string, label: string) => page.getByRole("combobox", { name: t("importSheet.map.target", { sheet: "Staff", column, label }) });
  await field("C", "Locker").selectOption("job");
  const take = page.getByRole("checkbox", { name: t("importSheet.leftOut.takeAs", { label: "Mobile", field: t("import.target.phone") }) });
  await take.check();
  await says(2, "Locker, Bus, Remark, Car");
  await browserExpect(field("B", "Mobile")).toHaveValue("phone");
  await browserExpect(field("C", "Locker")).toHaveValue("job");
  await take.uncheck();
  await says(1, "Mobile, Locker, Bus, Remark");
  await browserExpect(field("B", "Mobile")).toHaveValue("");
  await take.check();

  // The rest is counted; the count opens the sheet's columns.
  await page.getByRole("button", { name: t("importSheet.remap", { name: "Site" }) }).or(page.getByRole("button", { name: t("importSheet.map", { name: "Site" }) })).click();
  await browserExpect(field("B", "Mobile")).toHaveCount(0);
  await page.getByRole("button", { name: t("importSheet.leftOut.moreOf", { count: 1, sheet: "Staff" }) }).click();
  await browserExpect(field("B", "Mobile")).toHaveValue("phone");
  await browserExpect(page.getByRole("heading", { name: t("importSheet.sheet", { name: "Staff" }) })).toBeFocused();

  await page.getByRole("button", { name: t("importSheet.confirmSaved", { count: 2 }) }).click();
  expect(await page.evaluate(() => (window as unknown as { confirmed: unknown[] }).confirmed)).toEqual([{
    Staff: { header_row: 1, columns: { A: "name", B: "phone", C: null, D: null, E: null, F: null, G: null } },
    Site: { header_row: 1, columns: { A: "name" } },
  }]);
}, 60_000);

test("the list reads in both themes, on a phone and a desktop", async () => {
  expect(await scanWcag22Matrix(mounted.page)).toEqual([]);
}, 60_000);
