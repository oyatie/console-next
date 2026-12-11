// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect as dom } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;

// A setup rollback the server answers as running, whose plan re-read is then refused, as it is once a rollback is filed.
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "rollback-panel-test",
    readySelector: "button",
    viewport: { width: 1280, height: 900 },
    moduleCode: `
      import React from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { loadCatalog } from '@console/i18n';
      import { RollbackPanel } from '/apps/web/src/features/import/ui/rollback-panel.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      const run = {
        id: '00000000-0000-0000-0000-000000000001', source_filename: 'synthetic-roster.xlsx', status: 'APPLIED',
        created_at: '2026-10-01T01:00:00Z', applied_at: '2026-10-01T02:00:00Z', applied_by: { id: 'actor', name: 'Synthetic operator' },
        apply_summary: { input_rows: 1, inserted: 1, updated: 0, skipped: 0, companies: [] },
        rolled_back_at: null, rolled_back_by: null, rollback_reason_code: null, rollback_note: null, apply_job_state: null,
        rollback: { job: null, mode: 'SETUP', window_until: null, window_days: 14, pending_request: null, refusal_code: null }, allowed: ['preview_rollback'],
      };
      const plan = {
        run_id: run.id, mode: 'SETUP', basis: 'DIRECT', window_until: null, window_days: 14, preview_digest: 'a'.repeat(64), allowed: ['rollback'], blockers: [],
        rows: [{ employee_id: 'person-new', employee_number: 'E-0001', inserted: true, fields: [], effects: [] }],
      };
      const json = (body, status = 200) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
      window.planReads = 0;
      window.refused = false;
      window.fetch = async (request) => {
        const path = new URL(request.url).pathname;
        if (path.endsWith('/rollback/preview')) {
          window.planReads++;
          return window.refused ? json({ error: { code: 'import_rollback_pending', message: 'pending' } }, 409) : json(plan);
        }
        if (path.endsWith('/rollback')) {
          window.refused = true;
          return json({ ...run, status: 'ROLLBACK_RUNNING' });
        }
        return json({ error: { code: 'not_found', message: 'not found' } }, 404);
      };
      const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
      window.client = client;
      function Host() {
        const [current, setCurrent] = React.useState(run);
        window.reportFailed = () => setCurrent({ ...run, rollback: { ...run.rollback, job: { error: { status: 409, code: 'import_rollback_failed', message: 'failed' } } } });
        return React.createElement(RollbackPanel, { run: current, onChanged: () => undefined });
      }
      const root = createRootRoute({ component: Host });
      const router = createRouter({ routeTree: root });
      await router.load();
      createRoot(document.getElementById('root')).render(
        React.createElement(QueryClientProvider, { client }, React.createElement(RouterProvider, { router })));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test("an answered rollback stays the panel's one status through a refused plan re-read, until the run reads again", async () => {
  const { page } = mounted;
  const panel = page.locator("section");
  await page.getByText(t("importRollback.acknowledged"), { exact: true }).click();
  await page.getByRole("button", { name: t("importRollback.execute"), exact: true }).click();
  await dom(panel.getByRole("status")).toHaveText(t("importRollback.running"));
  // The answer re-reads the plan, and the re-read is refused while the run still reads applied.
  await page.waitForFunction(() => (window as unknown as { planReads: number }).planReads >= 2);
  await dom(panel.getByRole("status")).toHaveCount(1);
  await dom(panel.getByRole("status")).toHaveText(t("importRollback.running"));
  await dom(panel.getByRole("button")).toHaveCount(0);
  await dom(panel.getByRole("alert")).toHaveCount(0);
  // The run reads again and reports the job failed: the answer no longer speaks for it, and a fresh plan is offered.
  await page.evaluate(() => {
    const w = window as unknown as { refused: boolean; reportFailed: () => void; client: { invalidateQueries: () => Promise<void> } };
    w.refused = false;
    w.reportFailed();
    return w.client.invalidateQueries();
  });
  await dom(panel.getByRole("button", { name: t("importRollback.execute"), exact: true })).toBeVisible();
  await dom(panel.getByRole("status")).toHaveCount(0);
});
