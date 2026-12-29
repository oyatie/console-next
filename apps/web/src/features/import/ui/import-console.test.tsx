// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from "@tanstack/react-router";
import { loadCatalog, t } from "@console/i18n";
import { excludeReasonsQuery, runQuery, type ImportRun } from "../api";
import { entitiesRef } from "../../../reference/entity/api";
import { authzQuery } from "../../../reference/authz/api";
import { rulesQuery } from "../../../reference/identifiers/api";
import type { ImportPreview, ImportReport } from "../domain/contract";
import { DoneStep } from "./done-step";
import { ImportConsole } from "./import-console";

beforeAll(() => loadCatalog("ko"));

const appliedRun: ImportRun = {
  id: "r1", source_filename: "synthetic-roster.xlsx", status: "APPLIED", apply_job_state: "done",
  created_at: "2026-10-01T02:00:00Z", applied_at: "2026-10-01T02:00:00Z", applied_by: { id: "operator", name: "Synthetic operator" },
  apply_summary: { input_rows: 3, inserted: 3, updated: 0, skipped: 0, companies: [] },
  rolled_back_at: null, rolled_back_by: null, rollback_reason_code: null, rollback_note: null,
  rollback: { job: null, refusal_code: null, mode: "GOVERNED", window_until: null, window_days: 14, pending_request: null }, allowed: [],
};
const labels = () => [t("import.again"), t("import.viewEmployees")];

/** The applied run's page markup, and the result card inside it. */
async function applied(component: () => ReactNode, rights?: Awaited<ReturnType<typeof authzQuery.queryFn>>) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, retryOnMount: false, staleTime: Infinity } } });
  if (rights) await client.prefetchQuery({ ...authzQuery, queryFn: async () => rights });
  await client.prefetchQuery({ ...runQuery(appliedRun.id), queryFn: async () => appliedRun });
  const root = createRootRoute({ component: Outlet });
  const app = createRoute({ getParentRoute: () => root, id: "app", component: Outlet });
  const page = createRoute({ getParentRoute: () => app, path: "/people/import", validateSearch: (search: Record<string, unknown>) => search, component });
  const router = createRouter({ routeTree: root.addChildren([app.addChildren([page])]), history: createMemoryHistory({ initialEntries: [`/people/import?run=${appliedRun.id}`] }) });
  await router.load();
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  const card = html.match(/<section[^>]*aria-labelledby="import-done"[\s\S]*?<\/section>/)?.[0] ?? "";
  expect(card).toContain(appliedRun.source_filename);
  return { html, card };
}

test("the applied result offers each next step once, from the wizard's action bar", async () => {
  const { html, card } = await applied(ImportConsole);
  for (const label of labels()) {
    expect(html.split(`>${label}</a>`), label).toHaveLength(2);
    expect(card, label).not.toContain(`>${label}</a>`);
  }
});

// The applied result's preview and reconciliation land after the result is drawn and can run hundreds of rows long: the
// next steps stay docked at the page's foot instead of being pushed out of view.
test("the applied result keeps its next steps in the docked action bar", async () => {
  const { html } = await applied(ImportConsole);
  const bar = html.match(/<div[^>]*data-sticky="true"[^>]*>[\s\S]*?<\/div><\/div>/)?.[0] ?? "";
  for (const label of labels()) expect(bar, label).toContain(`>${label}</a>`);
});

// The reader's rights can be known after the page is drawn.
test("the link to hand out logins comes after the others, so none of them moves when it arrives", async () => {
  const links = async (rights?: Parameters<typeof applied>[1]) => {
    const { html } = await applied(ImportConsole, rights);
    return [...html.matchAll(/<a [^>]*>([^<]*)<\/a>/g)].map(([, label]) => label).filter(label => next.includes(label!));
  };
  const others = [t("empRec.import.link"), t("import.gaps.dataHealth"), t("unplaced.title")];
  const next = [...others, t("setup.fix.hand_out_logins")];
  expect(await links()).toEqual(others);
  expect(await links({ branch_scope: { kind: "all" }, capabilities: [{ feature: "user_manage", permission: "allow", branch_scope: { kind: "all" }, org_wide: true, scoped: false }] } as unknown as Parameters<typeof applied>[1])).toEqual(next);
});

const skippedReport = { skipped_rows: [{ sheet: "Sheet1", row: 2, source_key: "synthetic-key", outcome: "skipped" }] } as ImportReport;

test.each([[false, false], [false, true], [true, false], [true, true]] as const)("the result card keeps its own next steps only outside the Console shell (shell: %s, skipped rows: %s)", async (shell, skipped) => {
  // Classic omits the prop, as its page does.
  const { card } = await applied(() => <DoneStep runId={appliedRun.id} shellActions={shell || undefined} report={skipped ? skippedReport : undefined} />);
  for (const label of labels()) expect(card.includes(`>${label}</a>`), label).toBe(!shell);
  expect(card.includes(t("import.downloadSkippedCsv", { count: 1 }))).toBe(skipped);
  expect(card.includes("form__actions"), "an empty action row").toBe(!shell || skipped);
});

test("while the page holds the uploaded file, the rows left out come back in it instead of as a list", async () => {
  const uploaded = { file: new Blob(), preview: { sheets: [] } as unknown as ImportPreview };
  const { card } = await applied(() => <DoneStep runId={appliedRun.id} report={skippedReport} uploaded={uploaded} />);
  expect(card).toContain(t("importReview.downloadSkipped", { count: 1 }));
  expect(card).not.toContain(t("import.downloadSkippedCsv", { count: 1 }));
});

/** The first screen's markup, with its reference reads answered. */
async function first(search = "") {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, retryOnMount: false, staleTime: Infinity } } });
  await client.prefetchQuery({ ...entitiesRef, queryFn: async () => ({ items: [] }) });
  await client.prefetchQuery({ ...rulesQuery, queryFn: async () => ({ items: [] }) });
  await client.prefetchQuery({ ...excludeReasonsQuery, queryFn: async () => ({ items: [] }) });
  const root = createRootRoute({ component: Outlet });
  const app = createRoute({ getParentRoute: () => root, id: "app", component: Outlet });
  const page = createRoute({ getParentRoute: () => app, path: "/people/import", validateSearch: (s: Record<string, unknown>) => s, component: ImportConsole });
  const router = createRouter({ routeTree: root.addChildren([app.addChildren([page])]), history: createMemoryHistory({ initialEntries: [`/people/import${search}`] }) });
  await router.load();
  return renderToStaticMarkup(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

test.each(["", "?mode=paste"])("the first screen asks how to bring people in once, and offers the form beside the file pick (%s)", async (search) => {
  const html = await first(search);
  // One way-in control: file, pasted list or sheet, each once.
  for (const label of [t("importEntry.upload"), t("setup.path.paste"), t("importEntry.open")]) expect(html.split(`>${label}</button>`), label).toHaveLength(2);
  expect(html).not.toContain(`>${t("setup.paste.source")}<`);
  expect(html.match(/aria-pressed="true"/g)).toHaveLength(1);
  // The form download is not one of the ways in: it sits with the file pick, outside the way-in group.
  const group = html.match(/<div role="group"[^>]*>[\s\S]*?<\/div>/)![0];
  expect(group).not.toContain(t("import.form.download"));
  if (!search) expect(html.indexOf(t("import.form.download"))).toBeGreaterThan(html.indexOf(`>${t("uiFileDrop.pick")}</button>`));
});
