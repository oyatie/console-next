// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { loadCatalog, t } from "@console/i18n";
import { DoneStep } from "./done-step";
import { JobStep } from "./job-step";
import { applyJobQuery, runQuery } from "../api";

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

test("the Console result leaves its next steps to the screen's action bar, so each is named once", async () => {
  const client = new QueryClient();
  await client.prefetchQuery({ ...runQuery("synthetic-run"), queryFn: async () => ({
    id: "synthetic-run", source_filename: "synthetic-roster.xlsx", status: "ROLLED_BACK", created_at: "2026-10-01T01:00:00Z",
    applied_at: null, applied_by: null, apply_summary: null, rolled_back_at: null, rolled_back_by: null, rollback_reason_code: null,
    rollback_note: null, apply_job_state: null, allowed: [],
    rollback: { job: null, mode: "SETUP", window_until: null, window_days: 14, pending_request: null, refusal_code: null },
  }) });
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  const screen = (consoleMode: boolean) => renderToStaticMarkup(<RouterContextProvider router={router}><QueryClientProvider client={client}><DoneStep runId="synthetic-run" consoleMode={consoleMode} /></QueryClientProvider></RouterContextProvider>);
  for (const name of [t("import.again"), t("import.viewEmployees")]) {
    expect(screen(false)).toContain(name);
    expect(screen(true)).not.toContain(name);
  }
  expect(screen(true)).toContain("synthetic-roster.xlsx");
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
