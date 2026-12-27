// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { loadCatalog, t } from "@console/i18n";
import { DoneStep } from "./done-step";
import { JobStep } from "./job-step";
import { applyJobQuery, crewsQuery, runQuery } from "../api";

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
