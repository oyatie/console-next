// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { loadCatalog, t } from "@console/i18n";
import { runQuery, type ImportRun } from "../api";
import { ImportConsole } from "./import-console";

beforeAll(() => loadCatalog("ko"));

const appliedRun: ImportRun = {
  id: "r1", source_filename: "synthetic-roster.xlsx", status: "APPLIED", apply_job_state: "done",
  created_at: "2026-10-01T02:00:00Z", applied_at: "2026-10-01T02:00:00Z", applied_by: { id: "operator", name: "Synthetic operator" },
  apply_summary: { input_rows: 3, inserted: 3, updated: 0, skipped: 0, companies: [] },
  rolled_back_at: null, rolled_back_by: null, rollback_reason_code: null, rollback_note: null,
  rollback: { job: null, refusal_code: null, mode: "GOVERNED", window_until: null, window_days: 14, pending_request: null }, allowed: [],
};

test("the applied result offers each next step once, from the wizard's action bar", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, retryOnMount: false, staleTime: Infinity } } });
  await client.prefetchQuery({ ...runQuery(appliedRun.id), queryFn: async () => appliedRun });
  const root = createRootRoute({ component: Outlet });
  const app = createRoute({ getParentRoute: () => root, id: "app", component: Outlet });
  const page = createRoute({ getParentRoute: () => app, path: "/people/import", validateSearch: (search: Record<string, unknown>) => search, component: ImportConsole });
  const router = createRouter({ routeTree: root.addChildren([app.addChildren([page])]), history: createMemoryHistory({ initialEntries: [`/people/import?run=${appliedRun.id}`] }) });
  await router.load();
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  expect(html).toContain('id="import-done"');
  for (const label of [t("import.again"), t("import.viewEmployees")]) {
    expect(html.split(`>${label}</a>`), label).toHaveLength(2);
  }
});
