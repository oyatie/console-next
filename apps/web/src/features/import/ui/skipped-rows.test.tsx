// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import type { ReactNode } from "react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { loadCatalog, t } from "@console/i18n";
import { applyJobQuery, runQuery, runsQuery, type ImportRun } from "../api";
import { LEFT_OUT, leftOut, refusalLabel } from "../present";
import { DoneStep } from "./done-step";
import { RecentRuns } from "./recent-runs";
import { SkippedRows } from "./skipped-rows";

// Rows an apply held back stay in the app: the run lists them with why, the import list counts them.

beforeAll(() => loadCatalog("ko"));
const run = {
  id: "synthetic-run", source_filename: "synthetic.xlsx", status: "APPLIED", apply_job_state: "done",
  created_at: "2026-12-01T01:00:00Z", applied_at: "2026-12-01T02:00:00Z", applied_by: null,
  apply_summary: { input_rows: 5, inserted: 2, updated: 0, skipped: 3, companies: [] },
  rolled_back_at: null, rolled_back_by: null, rollback_reason_code: null, rollback_note: null,
  rollback: { job: null, mode: "SETUP", window_until: null, window_days: 14, pending_request: null, refusal_code: null }, allowed: [],
} as unknown as ImportRun;
const skipped = [
  { sheet: "S1", row: 3, source_key: "S1:3", employee_number: "E-3", outcome: "refused", reason_code: "rrn_invalid" },
  { sheet: "S1", row: 4, source_key: "S1:4", employee_number: null, outcome: "refused", reason_code: "identity_number_required" },
  { sheet: "S1", row: 6, source_key: "S1:6", employee_number: "E-6", outcome: "refused", reason_code: "name_missing" },
];

const held = [{ sheet: "S1", row: 5, source_key: "S1:5", name: "Own Clerk", employee_number: "E-5", outcome: "unchanged" as const, deferred: [
  { field: "position", from: "Assistant", to: "Manager", route: "makers_record" }, { field: "rrn", from: null, to: null, route: "makers_record" },
] }];

async function screen(node: ReactNode) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  await client.prefetchQuery({ ...runQuery(run.id), queryFn: async () => run });
  await client.prefetchQuery({ ...runsQuery, queryFn: async () => ({ items: [run], next_cursor: null }) });
  await client.prefetchQuery({ ...applyJobQuery(run.id), queryFn: async () => ({
    run_id: run.id, state: "done", total: 4, done: 4, report: { input_rows: 5, inserted: 2, updated: 0, skipped: 3, companies: [], skipped_rows: skipped, held_rows: held },
  }) });
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  return renderToStaticMarkup(<RouterContextProvider router={router}><QueryClientProvider client={client}>{node}</QueryClientProvider></RouterContextProvider>);
}

test("a stored result lists the rows it did not apply with where they are and why", async () => {
  const out = await screen(<DoneStep runId={run.id} />);
  expect(out).toContain(t("import.done.skipped", { count: 3 }));
  expect(out).toContain(t("importReview.place", { sheet: "S1", cell: "3" }));
  expect(out).toContain(refusalLabel("rrn_invalid"));
  expect(out).toContain(refusalLabel("identity_number_required"));
  expect(out).toContain(t("importReview.refusal.name_missing"));
  expect(out).toContain('href="/people/import"');
});

test("thousands of rows not applied are counted, a hundred are drawn, and all are said to be in the file", () => {
  const rows = Array.from({ length: 2_000 }, (_, i) => ({ ...skipped[2]!, row: i + 2, source_key: `S1:${i + 2}` }));
  const out = renderToStaticMarkup(<SkippedRows rows={rows} />);
  expect(out).toContain(t("importReview.leftOutFirst", { count: 2_000, shown: 100 }));
  expect(out).toContain(t("importReview.place", { sheet: "S1", cell: "101" }));
  expect(out).not.toContain(t("importReview.place", { sheet: "S1", cell: "102" }));
  expect(renderToStaticMarkup(<SkippedRows rows={rows.slice(0, 100)} />)).toContain(t("import.done.skipped", { count: 100 }));
});

test("the own line of whoever imported can be read later by the colleague who writes it, on the page and in the file", async () => {
  const out = await screen(<DoneStep runId={run.id} />);
  expect(out).toContain("Own Clerk");
  expect(out).toContain("Assistant → Manager");
  expect(out).toContain(t("importChanges.makersRecord"));
  expect(out).toContain(t("import.downloadSkippedCsv", { count: 4 }));
  const change = t("import.rows.change", { field: t("import.target.position"), before: "Assistant", after: "Manager" });
  expect(leftOut(skipped, held)[2]).toEqual(["S1", 6, "S1:6", "E-6", "refused", "name_missing", ""]);
  expect(leftOut(skipped, held)[3]).toEqual(["S1", 5, "S1:5", "E-5", "unchanged", "makers_record", `${change}; ${t("import.target.rrn")}`]);
  expect(LEFT_OUT).toHaveLength(leftOut(skipped, held)[0]!.length);
});

test("the import list counts a run's rows not applied beside the rows it wrote", async () => {
  const out = await screen(<RecentRuns />);
  expect(out).toContain(t("import.summary", { inserted: 2, updated: 0, skipped: 3 }));
  expect(out).toContain(`href="/people/import?run=${run.id}"`);
});
