// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { startHarness } from "../../../lib/browser-test";

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("run-retro-sheet", `
    import { createElement } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { configure } from '@console/api';
    import { loadCatalog } from '@console/i18n';
    import { RunRetroSheet } from '/apps/web/src/features/payroll/ui/run-retro-sheet.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko'); configure({ baseUrl: location.origin });
    createRoot(document.getElementById('root')).render(createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
      createElement(RunRetroSheet, { detail: { can_record_retro: true, run: { id: 'r-1', period_end: '2026-12-31' }, lines: [] }, onClose: () => {} })));
  `);
}, 60_000);
afterAll(async () => { await h?.close(); });

// Each amount starts at 0: typed before that 0, an amount would be paid ten times over.
test.each(["payroll.retro.deltaBase", "payroll.retro.deltaOvertime", "payroll.retro.deltaTaxable", "payroll.retro.deltaNontaxable"] as const)("%s clicked into before its 0 is typed over", async (name) => {
  const { page, url } = h;
  await page.route("**/api/v1/**", (route) => route.fulfill({ json: { items: [], unavailable: [] } }));
  await page.goto(url);
  const amount = page.getByLabel(t(name));
  await expect(amount).toHaveValue("0");
  await amount.click({ position: { x: 3, y: 10 } });
  await page.keyboard.type("-300000");
  await expect(amount).toHaveValue("-300000");
});
