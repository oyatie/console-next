// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { expect as browserExpect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, scanWcag22Matrix, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;

// Three sheets, in Console, on a phone. Two have all their columns as saved; the first of them leaves out headings of
// fields that no other column brings, and more than are named. The third was never confirmed. What is sent is read as the
// server reads it: a sheet all of whose columns are given is confirmed, another one waits as before.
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
      const column = (letter, label, target = null, source = 'remembered') => ({ column: letter, label, target, source, filled: 2 });
      const sheet = (name, columns, known = {}) => ({
        name, status: 'needs_mapping', needs_confirmation: true, rows: 2, header_row: 1, columns: [column('A', 'Name', 'name'), ...columns],
        left_out: columns.filter(c => c.label && !c.target).map(c => ({ column: c.column, heading: c.label, catalogue_target: known[c.column] })),
      });
      const first = [
        sheet('Staff', ['Mobile', 'Locker', 'Size', 'Licence 1', 'Licence 2', 'Bus', ''].map((label, i) => column('BCDEFGH'[i], label)), { B: 'phone', E: 'qualifications', F: 'qualifications' }),
        sheet('Site', [column('B', 'Phone')], { B: 'phone' }),
        sheet('New', [column('B', 'Team', 'org_unit', 'catalog')]),
      ];
      const read = (sheets, m) => sheets.map(s => {
        if (m[s.name]?.skip) return { name: s.name, status: 'skipped', source: 'operator', rows: 0 };
        const given = m[s.name]?.columns;
        return given ? { ...s, status: 'mapped', needs_confirmation: false, left_out: [], columns: s.columns.map(c => ({ ...c, target: given[c.column], source: 'operator' })) } : s;
      });
      window.sent = [];
      const Panel = () => {
        const [mapping, setMapping] = useState({});
        const [preview, setPreview] = useState({ run_id: 'run-1', sheets: first, available_targets: ['name', 'phone', 'job', 'org_unit', 'qualifications'] });
        const onRemap = m => {
          window.sent.push(m);
          if (window.refuse) return;
          setMapping(m);
          setPreview({ ...preview, run_id: 'run-' + (window.sent.length + 1), sheets: read(preview.sheets, m) });
        };
        return React.createElement(SheetsPanel, { preview, mapping, busy: false, onRemap, onAnswer: setMapping });
      };
      createRoot(document.getElementById('root')).render(React.createElement('main', { style: { overflowX: 'auto' } }, React.createElement(Panel)));
    `,
  });
}, 60_000);

beforeEach(async () => {
  await mounted.page.reload();
  await browserExpect(mounted.page.locator("#import-sheets-saved")).toBeVisible();
});

afterAll(async () => {
  await mounted?.close();
});

const button = (name: string) => mounted.page.getByRole("button", { name, exact: true });
const item = (name: string) => mounted.page.locator("#import-sheets-saved > li").filter({ hasText: new RegExp(`^${name} · `) });
const says = (name: string, count: number, names?: string) =>
  browserExpect(item(name)).toContainText(`${t("importSheet.confirmSaved.item", { name, count })}${names ? ` · ${t("importSheet.leftOut", { names })}` : ""}`);
const field = (sheet: string, column: string, label: string) => mounted.page.getByRole("combobox", { name: t("importSheet.map.target", { sheet, column, label }), exact: true });
const take = (sheet: string, label: string, target: string) => item(sheet).getByRole("checkbox", { name: t("importSheet.leftOut.takeAs", { label, field: t(`import.target.${target}` as "import.target.phone") }) });
const confirm = (count: number) => button(t("importSheet.confirmSaved", { count }));
const more = (count: number) => button(t("importSheet.leftOut.moreOf", { count, sheet: "Staff" }));
const sent = () => mounted.page.evaluate(() => (window as unknown as { sent: unknown[] }).sent);

test("the one click names what it leaves out, and a heading of a known field is taken there in one press", async () => {
  await says("Staff", 1, "Mobile, Licence 1, Licence 2, Locker");
  await says("Site", 1, "Phone");
  await browserExpect(mounted.page.locator("#import-sheets-saved > li")).toHaveCount(2);
  expect(await mounted.page.locator("main").evaluate(el => el.scrollWidth - el.clientWidth)).toBe(0);
  await take("Staff", "Mobile", "phone").check();
  await take("Staff", "Licence 1", "qualifications").check();
  // The field takes several columns, so the second is still offered.
  await browserExpect(take("Staff", "Licence 2", "qualifications")).not.toBeChecked();
  await says("Staff", 3, "Licence 2, Locker, Size, Bus");
  await browserExpect(field("Staff", "B", "Mobile")).toHaveValue("phone");
  await take("Staff", "Licence 1", "qualifications").uncheck();
  await browserExpect(field("Staff", "E", "Licence 1")).toHaveValue("");
  await confirm(2).click();
  expect(await sent()).toEqual([{
    Staff: { header_row: 1, columns: { A: "name", B: "phone", C: null, D: null, E: null, F: null, G: null, H: null } },
    Site: { header_row: 1, columns: { A: "name", B: null } },
  }]);
}, 60_000);

test("what is chosen in a sheet's columns stands beside the button and is what it sends, whichever sheet is open", async () => {
  await take("Staff", "Mobile", "phone").check();
  await field("Staff", "B", "Mobile").selectOption("");
  await browserExpect(take("Staff", "Mobile", "phone")).not.toBeChecked();
  await field("Staff", "B", "Mobile").selectOption("phone");
  await browserExpect(take("Staff", "Mobile", "phone")).toBeChecked();
  await field("Staff", "D", "Size").selectOption("job");
  await says("Staff", 3, "Licence 1, Licence 2, Locker, Bus");

  // Another sheet's columns are opened and changed; both keep what was chosen.
  await button(t("importSheet.map", { name: "Site" })).click();
  await browserExpect(field("Staff", "D", "Size")).toHaveCount(0);
  await field("Site", "B", "Phone").selectOption("phone");
  await says("Site", 2);
  await browserExpect(take("Site", "Phone", "phone")).toBeChecked();
  await button(t("importSheet.map", { name: "Staff" })).click();
  await browserExpect(field("Staff", "D", "Size")).toHaveValue("job");
  await confirm(2).click();
  expect(await sent()).toEqual([{
    Staff: { header_row: 1, columns: { A: "name", B: "phone", C: null, D: "job", E: null, F: null, G: null, H: null } },
    Site: { header_row: 1, columns: { A: "name", B: "phone" } },
  }]);
}, 60_000);

test("a sheet saved alone sends nothing of the others and takes nothing from them", async () => {
  const { page } = mounted;
  await take("Staff", "Mobile", "phone").check();
  await button(t("importSheet.map", { name: "Site" })).click();
  await field("Site", "B", "Phone").selectOption("phone");
  // Refused: what was chosen stays.
  await page.evaluate(() => Object.assign(window, { refuse: true }));
  await button(t("importSheet.map.save", { name: "Site" })).click();
  await browserExpect(field("Site", "B", "Phone")).toHaveValue("phone");
  await page.evaluate(() => Object.assign(window, { refuse: false }));
  await button(t("importSheet.map.save", { name: "Site" })).click();

  const site = { header_row: 1, columns: { A: "name", B: "phone" } };
  await browserExpect(item("Site")).toHaveCount(0);
  expect(await sent()).toEqual([{ Site: site }, { Site: site }]);
  // The first sheet that waits is open, with its choice and every column, the one without a heading too.
  await browserExpect(take("Staff", "Mobile", "phone")).toBeChecked();
  await browserExpect(field("Staff", "B", "Mobile")).toHaveValue("phone");
  await browserExpect(field("Staff", "H", "")).toBeVisible();
  await confirm(1).click();
  expect(((await sent()) as { Staff: { columns: unknown } }[])[2]!.Staff.columns).toEqual({ A: "name", B: "phone", C: null, D: null, E: null, F: null, G: null, H: null });
}, 60_000);

test("a sheet that cannot be sent as it stands says why in its place, and the others can still be confirmed", async () => {
  await field("Staff", "D", "Size").selectOption("name");
  await browserExpect(item("Staff")).toContainText(`Staff · ${t("importSheet.map.problem.duplicate")}`);
  await confirm(1).click();
  await browserExpect(item("Site")).toHaveCount(0);
  await browserExpect(item("Staff")).toContainText(t("importSheet.map.problem.duplicate"));
  await browserExpect(confirm(1)).toHaveCount(0);
  await field("Staff", "D", "Size").selectOption("");
  await browserExpect(confirm(1)).toBeVisible();
  await mounted.page.getByRole("checkbox", { name: t("importSheet.map.skip", { name: "Staff" }) }).check();
  await browserExpect(item("Staff")).toHaveText(`Staff · ${t("importSheet.status.skipped")}`);
  await confirm(1).click();
  // What was sent is done with: the sheet stands as it was read, and is read anew from there.
  await button(t("importSheet.remap", { name: "Staff" })).click();
  await mounted.page.getByRole("checkbox", { name: t("importSheet.map.skip", { name: "Staff" }) }).uncheck();
  await button(t("importSheet.map.save", { name: "Staff" })).click();
  expect(await sent()).toMatchObject([{ Site: { columns: { B: null } } }, { Staff: { skip: true } }, { Staff: { skip: false } }]);
}, 60_000);

test("the count of the rest opens the sheet's columns", async () => {
  await button(t("importSheet.map", { name: "New" })).click();
  await browserExpect(field("Staff", "B", "Mobile")).toHaveCount(0);
  await more(2).click();
  await browserExpect(field("Staff", "B", "Mobile")).toBeVisible();
  await browserExpect(mounted.page.getByRole("heading", { name: t("importSheet.sheet", { name: "Staff" }) })).toBeFocused();
}, 60_000);

test("the list reads in both themes, on a phone and a desktop", async () => {
  expect(await scanWcag22Matrix(mounted.page)).toEqual([]);
}, 60_000);
