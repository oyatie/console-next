// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;

// The history as the org page embeds it in Console's fixed-height frame at desktop width, its reads already answered.
// One long actor name widens the head's actor select until the filters sit on their own line under the title.
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "org-history-frame-test",
    readySelector: "[data-pane-grid] table",
    viewport: { width: 1280, height: 720 },
    moduleCode: `
      import React from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog } from '@console/i18n';
      import { PageHeadingLevel, PageScope } from '/apps/web/src/ui/page/page-scope.ts';
      import { HistoryPage } from '/apps/web/src/features/org-bulk/ui/history-page.tsx';
      import { changesQuery, entityBatchesQuery, orgBatchesQuery, structureQuery } from '/apps/web/src/features/org-bulk/api.ts';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      document.documentElement.dataset.theme = 'light';
      const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
      const at = new Date(Date.now() - 3600_000).toISOString();
      client.setQueryData(orgBatchesQuery.queryKey, { items: [{ id: 'b1', kind: 'APPLY', undoes: null, undone_by: null, undoable: true,
        actor_id: 'a1', actor_name: 'u00000000@synthetic-tenant-account-0000', actions: ['org_unit.create'], unit_names: ['품질팀'], created_at: at, units: [{ org_unit_id: 'u1', version: 1, op_index: 0 }] }] });
      client.setQueryData(entityBatchesQuery.queryKey, { items: [] });
      client.setQueryData(changesQuery.queryKey, { items: [] });
      client.setQueryData(structureQuery.queryKey, { entities: [] });
      createRoot(document.getElementById('root')).render(
        React.createElement(QueryClientProvider, { client },
          React.createElement(PageScope.Provider, { value: { landmark: true, embedded: true } },
            React.createElement(PageHeadingLevel.Provider, { value: 2 }, React.createElement(HistoryPage)))));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

const grid = () => mounted.page.locator("[data-pane-grid]").evaluate(el => el.getBoundingClientRect().toJSON());

// The head's filter row is nearly full at 1280 px: a reset that mounted with the first filter wrapped it, and the
// fixed frame gave the list a line less, moving it down under the pointer (the live journey's org history shift).
test("narrowing the history and resetting it keeps the list where it stood", async () => {
  const { page } = mounted;
  await page.evaluate(() => document.fonts.ready);
  const reset = page.getByRole("button", { name: "조건 초기화", exact: true });
  const before = await grid();
  const from = page.getByLabel("기록 시작일", { exact: true });
  await from.fill("2020-01-01");
  await from.blur();
  await element(reset).toBeEnabled();
  expect(await grid()).toEqual(before);
  await reset.click();
  await element(reset).toBeDisabled();
  expect(await grid()).toEqual(before);
  await page.setViewportSize({ width: 390, height: 844 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
});
