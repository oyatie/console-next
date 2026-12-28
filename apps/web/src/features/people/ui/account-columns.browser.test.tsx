// SPDX-License-Identifier: LicenseRef-Proprietary
// The accounts list's rows are one line high: a name and what tells it apart must not run into the next row.
import { expect } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "account-columns-test", lang: "en", readySelector: "[data-ready]", viewport: { width: 1280, height: 800 },
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { loadCatalog } from '@console/i18n';
      import { accountColumns } from '/apps/web/src/features/people/ui/account-columns.tsx';
      import { LongTable } from '/apps/web/src/ui/long-table/long-table.tsx';
      await loadCatalog('en');
      const rows = [1, 2, 3].map(n => ({ id: 'a' + n, display_name: 'Person ' + n, employee_id: 'e' + n, employee_name: 'Person ' + n, employee_number: 'E-00' + n,
        employee_company: 'Synthetic Foods', employee_org_unit: 'A department with a rather long name', sign_in_id: 'person' + n + '@synthetic', is_active: true, is_tenant_ops: n === 1, has_passkey: true, account_status: 'ACTIVE', created_at: '2026-12-28T09:00:00Z' }));
      const root = createRootRoute({ component: () => h('main', { 'data-ready': '' }, h(LongTable, { label: 'Accounts', columns: accountColumns(rows, 'a2'), rows, rowId: p => p.id, density: 'compact', total: 3 })) });
      const router = createRouter({ routeTree: root, history: createMemoryHistory({ initialEntries: ['/'] }) });
      await router.load();
      createRoot(document.getElementById('root')).render(h(RouterProvider, { router }));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

test("each account's name and details stay inside their own row", async () => {
  const rows = mounted.page.getByRole("row").filter({ hasText: "Person" });
  await expect(rows).toHaveCount(3);
  for (const row of await rows.all()) {
    await expect(row).toContainText("E-00");
    const box = (await row.boundingBox())!;
    for (const line of await row.locator("bdi").all()) {
      const text = (await line.boundingBox())!;
      expect(text.y).toBeGreaterThanOrEqual(box.y - 1);
      expect(text.y + text.height).toBeLessThanOrEqual(box.y + box.height + 1);
    }
  }
});
