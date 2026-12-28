// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "roster-hired-filter",
    readySelector: '[data-row-id="1"]',
    viewport: { width: 1440, height: 900 },
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog, t } from '@console/i18n';
      import { RosterTable } from '/apps/web/src/features/people/ui/roster-table.tsx';
      import { HiredFilter } from '/apps/web/src/features/people/ui/roster-hired-filter.tsx';
      import { OPTIONAL_COLUMNS } from '/apps/web/src/features/people/domain/columns.ts';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      const client = new QueryClient({ defaultOptions: { queries: { retry: false, enabled: false } } });
      const people = ['2023-05-01', '2024-03-02', '2025-01-02'].map((hire_date, i) => ({ id: String(i + 1), name: 'Person ' + (i + 1), employee_number: 'E-' + i, status: 'ACTIVE', hire_date, company: 'Northwind', employment_type: 'REGULAR' }));
      function Harness() {
        const [hired, setHired] = useState({}), [sort, setSort] = useState('name');
        const rows = people.filter(p => (!hired.from || p.hire_date >= hired.from) && (!hired.to || p.hire_date <= hired.to));
        return h('main', { 'data-sort': sort }, h(RosterTable, { consoleMode: true, density: 'compact', today: '2026-01-01', shown: OPTIONAL_COLUMNS, label: 'People', hasMore: false, onLoadMore: () => {}, empty: null,
          sort, onSort: setSort, rows, hiredFilter: h(HiredFilter, { ...hired, onChange: setHired }) }));
      }
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client }, h(Harness)));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

const names = () => mounted.page.locator("[data-row-id]").evaluateAll(rows => rows.map(row => (row as HTMLElement).dataset.rowId));

test("the hire date's header keeps the dates from and to, and stays the header that sorts", async () => {
  const { page } = mounted;
  const header = page.getByRole("columnheader", { name: t("people.col.hired"), exact: true });
  await header.getByRole("button", { name: t("people.hired.filter"), exact: true }).click();
  const dates = page.getByRole("dialog", { name: t("people.col.hired") });
  await dates.getByRole("textbox", { name: t("people.hired.from") }).fill("2024-01-01");
  await dates.getByRole("textbox", { name: t("people.hired.from") }).press("Tab");
  await expect.poll(names).toEqual(["2", "3"]);
  // Both ends in one visit: the panel is still open after the first.
  await dates.getByRole("textbox", { name: t("people.hired.to") }).fill("2024-12-31");
  await dates.getByRole("textbox", { name: t("people.hired.to") }).press("Enter");
  await expect.poll(names).toEqual(["2"]);
  await page.keyboard.press("Escape");
  await dates.waitFor({ state: "hidden" });
  expect(await page.locator("main").getAttribute("data-sort")).toBe("name");
  await header.click({ position: { x: 12, y: 10 } });
  await expect.poll(() => page.locator("main").getAttribute("data-sort")).toBe("hire_date");
  // Nothing in the header is cut off, sorted or not.
  const cut = await header.evaluate(el => [...el.children].some(child => child.getBoundingClientRect().right > el.getBoundingClientRect().right + 0.5));
  expect(cut).toBe(false);
});
