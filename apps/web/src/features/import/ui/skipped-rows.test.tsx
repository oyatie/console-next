// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { loadCatalog, t } from "@console/i18n";
import { applyJobQuery, runQuery, runsQuery, type ImportRun } from "../api";
import { refusalLabel } from "../present";
import { DoneStep } from "./done-step";
import { RecentRuns } from "./recent-runs";

// Rows an apply held back stay in the app: the run lists them with why, the import list counts them.

beforeAll(() => loadCatalog("ko"));
const run = {
  id: "synthetic-run", source_filename: "synthetic.xlsx", status: "APPLIED", apply_job_state: "done",
  created_at: "2026-12-01T01:00:00Z", applied_at: "2026-12-01T02:00:00Z", applied_by: null,
  apply_summary: { input_rows: 4, inserted: 2, updated: 0, skipped: 2, companies: [] },
  rolled_back_at: null, rolled_back_by: null, rollback_reason_code: null, rollback_note: null,
  rollback: { job: null, mode: "SETUP", window_until: null, window_days: 14, pending_request: null, refusal_code: null }, allowed: [],
} as unknown as ImportRun;
const skipped = [
  { sheet: "S1", row: 3, source_key: "S1:3", employee_number: "E-3", outcome: "refused", reason_code: "rrn_invalid" },
  { sheet: "S1", row: 4, source_key: "S1:4", employee_number: null, outcome: "refused", reason_code: "identity_number_required" },
];

async function screen(node: ReactNode) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  await client.prefetchQuery({ ...runQuery(run.id), queryFn: async () => run });
  await client.prefetchQuery({ ...runsQuery, queryFn: async () => ({ items: [run], next_cursor: null }) });
  await client.prefetchQuery({ ...applyJobQuery(run.id), queryFn: async () => ({
    run_id: run.id, state: "done", total: 4, done: 4, report: { input_rows: 4, inserted: 2, updated: 0, skipped: 2, companies: [], skipped_rows: skipped },
  }) });
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  return renderToStaticMarkup(<RouterContextProvider router={router}><QueryClientProvider client={client}>{node}</QueryClientProvider></RouterContextProvider>);
}

test("a stored result lists the rows it did not apply with where they are and why", async () => {
  const out = await screen(<DoneStep runId={run.id} />);
  expect(out).toContain(t("import.done.skipped", { count: 2 }));
  expect(out).toContain(t("importReview.place", { sheet: "S1", cell: "3" }));
  expect(out).toContain(refusalLabel("rrn_invalid"));
  expect(out).toContain(refusalLabel("identity_number_required"));
  expect(out).toContain('href="/people/import"');
});

test("the import list counts a run's rows not applied beside the rows it wrote", async () => {
  const out = await screen(<RecentRuns />);
  expect(out).toContain(t("import.summary", { inserted: 2, updated: 0, skipped: 2 }));
  expect(out).toContain(`href="/people/import?run=${run.id}"`);
});
