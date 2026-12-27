// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { chromium, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";

const EVENT = "00000000-0000-4000-8000-0000000000e1";
let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await pickerTestServer("access-log-inspector", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { loadCatalog } from '@console/i18n';
    import { AccessLogInspector } from '/apps/web/src/features/access-log/ui/access-log-inspector.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const event = { event_id: '${EVENT}', created_at: '2026-10-05T01:00:00Z', occurred_at: '2026-10-05T01:00:00Z', actor_id: null, actor_name: 'Synthetic actor', principal_type: 'USER',
      action: 'employee.export', target_type: 'employee', subject_count: 1, ip: null, outcome: 'ALLOWED', export_purpose: null, row_count: null, flags: ['download'] };
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(AccessLogInspector, { event, period: '2026-10' })));
  `);
  browser = await chromium.launch();
  page = await browser.newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("a record is confirmed as legitimate only with its summary: the press says so at the field and sends nothing", async () => {
  const sent: unknown[] = [];
  await page.route("**/api/v1/**", (route) => {
    sent.push(route.request().postDataJSON());
    return route.fulfill({ status: 201, json: {} });
  });
  const press = page.getByRole("button", { name: t("accessLog.review.recordFinding"), exact: true });
  await openBrowserTestPage(page, `http://localhost:${(server.httpServer!.address() as { port: number }).port}/access-log-inspector`, press);
  const summary = page.getByRole("textbox", { name: new RegExp(`^${t("accessLog.review.outcomeInput")}`) });
  await expect(summary).not.toHaveAttribute("aria-invalid");
  await press.click();
  await expect(page.getByText(t("common.failed.code.outcome_required"), { exact: true })).toBeVisible();
  await expect(summary).toBeFocused();
  await expect(summary).toHaveAccessibleDescription(t("common.failed.code.outcome_required"));
  await summary.fill("Checked with the team lead");
  await expect(page.getByText(t("common.failed.code.outcome_required"), { exact: true })).toHaveCount(0);
  await press.click();
  await expect(page.getByText(t("accessLog.review.findingReceipt"), { exact: true })).toBeVisible();
  // Only the finding itself was sent, and only once.
  expect(sent.filter(Boolean)).toEqual([{ event_id: EVENT, disposition: "confirmed", outcome: "Checked with the team lead", note: null }]);
});
