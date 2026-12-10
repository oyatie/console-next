// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { loadCatalog, t } from "@console/i18n";
import { ApiError, rollbackPreviewQuery, type ImportRun } from "../api";
import { RollbackPanel } from "./rollback-panel";

// A rollback request the server has answered, without sending one.
vi.mock("../../../lib/react/command", async (original) => {
  const actual = await original<typeof import("../../../lib/react/command")>();
  return { ...actual, useCommand: (opts: Parameters<typeof actual.useCommand>[0]) => ({ ...actual.useCommand(opts), data: { status: "ROLLBACK_RUNNING" } }) };
});

beforeAll(() => loadCatalog("ko"));

const run: ImportRun = {
  id: "00000000-0000-0000-0000-000000000001", source_filename: "synthetic-roster.xlsx", status: "APPLIED",
  created_at: "2026-10-01T01:00:00Z", applied_at: "2026-10-01T02:00:00Z", applied_by: { id: "actor", name: "Synthetic operator" },
  apply_summary: { input_rows: 2, inserted: 1, updated: 1, skipped: 0, companies: [] },
  rolled_back_at: null, rolled_back_by: null, rollback_reason_code: null, rollback_note: null,
  apply_job_state: null,
  rollback: { job: null, mode: "SETUP", window_until: null, window_days: 14, pending_request: null, refusal_code: null }, allowed: ["preview_rollback"],
};

// The answer re-reads the plan before the run: a refused re-read would drop the form, and the answer with it.
test("an answered rollback stays one status while the run still reads applied and the plan re-read is refused", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, retryOnMount: false, staleTime: Infinity } } });
  await client.prefetchQuery({ ...rollbackPreviewQuery(run.id), staleTime: 0, queryFn: async () => { throw new ApiError(409, "import_rollback_pending", "pending"); } });
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const out = renderToStaticMarkup(<RouterContextProvider router={router}><QueryClientProvider client={client}><RollbackPanel run={run} onChanged={() => undefined} /></QueryClientProvider></RouterContextProvider>);
  expect(out.match(/role="status"/g)).toHaveLength(1);
  expect(out).toContain(t("importRollback.running"));
  expect(out).not.toContain("<button");
  expect(out).not.toContain('role="alert"');
});
