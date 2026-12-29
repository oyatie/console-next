// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { loadCatalog, t } from "@console/i18n";
import { DoneStep } from "./done-step";
import { JobStep } from "./job-step";
import { applyJobQuery, crewsQuery, reconcileQuery, reconcileRowsQuery, runQuery } from "../api";
import type { ImportReport } from "../domain/contract";

beforeAll(() => loadCatalog("ko"));

test("completion actions wait for the stored result so loading metadata cannot move them", () => {
  const client = new QueryClient();
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const out = renderToStaticMarkup(<RouterContextProvider router={router}><QueryClientProvider client={client}><DoneStep runId="synthetic-run" /></QueryClientProvider></RouterContextProvider>);
  expect(out).toContain(t("common.loading"));
  expect(out).not.toContain(t("import.again"));
  expect(out).not.toContain(t("import.viewEmployees"));
  expect(out).not.toContain(t("importRollback.run.title"));
});

test("an applied run draws its gaps and rollback only with the crews' answer, so a late crews card never pushes them", async () => {
  const client = new QueryClient();
  await client.prefetchQuery({ ...runQuery("synthetic-run"), queryFn: async () => ({
    id: "synthetic-run", allowed: [], rollback: { pending_request: null, refusal_code: null, job: null, window_days: 7, window_until: null }, status: "APPLIED", source_filename: "synthetic.xlsx", apply_job_state: null, applied_at: null, applied_by: null, apply_summary: null,
  }) });
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const render = () => renderToStaticMarkup(<RouterContextProvider router={router}><QueryClientProvider client={client}><DoneStep runId="synthetic-run" /></QueryClientProvider></RouterContextProvider>);
  const pending = render();
  expect(pending).toContain(t("import.done.title"));
  expect(pending).not.toContain(t("importRollback.title"));
  await client.prefetchQuery({ ...crewsQuery("synthetic-run"), queryFn: async () => ({ run_id: "synthetic-run", applied: false, crews: [], held: [] }) });
  expect(render()).toContain(t("importRollback.title"));
});

test("the result names the columns left out of each sheet, and a sheet left out whole as skipped", async () => {
  const client = new QueryClient();
  await client.prefetchQuery({ ...runQuery("synthetic-run"), queryFn: async () => ({
    id: "synthetic-run", allowed: [], rollback: { pending_request: null, refusal_code: null, job: null, window_days: 7, window_until: null }, status: "APPLIED", source_filename: "synthetic.xlsx", apply_job_state: null, applied_at: null, applied_by: null, apply_summary: null,
    sheets: [
      { name: "Staff", status: "mapped", left_out: [{ column: "B", heading: "Mobile" }, { column: "C", heading: "Remark" }] },
      { name: "Site", status: "mapped" }, { name: "Notes", status: "skipped" }, { name: "Blank", status: "empty" },
    ],
  }) });
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const out = renderToStaticMarkup(<RouterContextProvider router={router}><QueryClientProvider client={client}><DoneStep runId="synthetic-run" /></QueryClientProvider></RouterContextProvider>);
  expect(out).toContain(`Staff · ${t("importSheet.leftOut", { names: "Mobile, Remark" })}</li>`);
  expect(out).toContain(`Notes · ${t("importSheet.status.skipped")}</li>`);
  expect(out).not.toMatch(/Site|Blank/);
  // The file goes in again from here, in one press.
  expect(out).toContain(t("import.again"));
});

test("a change left out is named with the apply's own answer, and its row is not called unchanged", async () => {
  const client = new QueryClient();
  await client.prefetchQuery({ ...runQuery("synthetic-run"), queryFn: async () => ({
    id: "synthetic-run", allowed: [], rollback: { pending_request: null, refusal_code: null, job: null, window_days: 7, window_until: null }, status: "APPLIED", source_filename: "synthetic.xlsx", apply_job_state: "done", applied_at: null, applied_by: null,
    apply_summary: { inserted: 0, updated: 0, skipped: 2, held_changes: 1 },
  }) });
  await client.prefetchQuery({ ...crewsQuery("synthetic-run"), queryFn: async () => ({ run_id: "synthetic-run", applied: false, crews: [], held: [] }) });
  await client.prefetchQuery({ ...reconcileQuery("synthetic-run"), queryFn: async () => ({
    run_id: "synthetic-run", placement: [], counts: { rows: 2, confirmed: 0, needs_check: 0, unchecked: 2 }, signoff: null,
    funnels: [{ sheet: "Staff", read: 2, preserved: 0, errors: 0, candidates: 2, inserted: 0, updated: 0, unchanged: 2, excluded: 0 }],
  }) });
  const checked = (row: number, name: string) => ({ source_key: `k${row}`, sheet: "Staff", row, name, employee_id: null, employee_number: null, outcome: "unchanged" as const, state: "UNCHECKED" as const, note: null, checked_by: null, checked_at: null, version: 1 });
  await client.prefetchQuery({ ...reconcileRowsQuery("synthetic-run"), queryFn: async () => ({ items: [checked(2, "Kim"), checked(3, "Lee")], next_cursor: null }) });
  const report = {
    input_rows: 2, inserted: 0, updated: 0, skipped: 2, companies: [], org_units_bound: 0,
    held_rows: [{ sheet: "Staff", row: 2, source_key: "k2", name: "Kim", outcome: "unchanged", deferred: [{ field: "exit_date", from: null, to: "2026-06-30", route: "exit_case" }] }],
  } as ImportReport;
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const out = renderToStaticMarkup(<RouterContextProvider router={router}><QueryClientProvider client={client}><DoneStep runId="synthetic-run" report={report} /></QueryClientProvider></RouterContextProvider>);
  expect(out).toContain(t("import.done.held", { count: 1 }));
  expect(out).toContain(t("import.route.exit_case"));
  for (const outcome of ["held", "unchanged"] as const) {
    const word = t(`import.outcome.${outcome}`);
    expect(out, "counted by sheet").toContain(`data-label="${word}"><span class="num">1</span>`);
    expect(out.split(`title="${word}"`).length - 1, `${outcome} rows`).toBe(1);
  }
});

test("a failed atomic apply promises no saved rows and drops the running heading", async () => {
  const client = new QueryClient();
  await client.prefetchQuery({ ...applyJobQuery("synthetic-run"), queryFn: async () => ({
    run_id: "synthetic-run", state: "failed", total: 2, done: 0,
    dry_run_digest: "synthetic-digest", requested_by: "synthetic-viewer",
  }) });
  const out = renderToStaticMarkup(<QueryClientProvider client={client}><JobStep runId="synthetic-run" onDone={() => {}} onFailed={() => {}} /></QueryClientProvider>);
  expect(out).toContain("아무 행도 저장하지 않았습니다");
  expect(out).not.toContain("이미 들어간");
  expect(out).not.toContain(t("importJob.title"));
  expect(out).toContain(t("importJob.back"));
});

test("an atomic apply timeout offers review and retry without splitting the file", () => {
  const out = t("import.timedOut", { rows: 300 });
  expect(out).toContain("아무 행도 저장하지 않았습니다");
  expect(out).not.toContain("이미 들어간");
  expect(out).not.toContain("나누어");
});


test.each(["import_apply_forbidden", "import_apply_timed_out"] as const)("a failed job names %s through the import refusal catalog", async code => {
  const client = new QueryClient();
  await client.prefetchQuery({ ...applyJobQuery("synthetic-run"), queryFn: async () => ({
    run_id: "synthetic-run", state: "failed", total: 2, done: 0,
    dry_run_digest: "synthetic-digest", requested_by: "synthetic-viewer", error: { code, message: "private database detail" },
  }) });
  const out = renderToStaticMarkup(<QueryClientProvider client={client}><JobStep runId="synthetic-run" onDone={() => {}} onFailed={() => {}} /></QueryClientProvider>);
  expect(out).toContain(code === "import_apply_timed_out" ? t("import.timedOut", { rows: 1 }) : t("import.error.import_apply_forbidden"));
  expect(out).not.toContain("private database detail");
  expect(out).toContain(t("importJob.back"));
});
