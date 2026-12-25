// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect, type Route } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { dropRoutes, openBrowserTestPage, startHarness } from "../../../lib/browser-test";

// What was asked for a file ends when the user goes to another one: an answer that still comes in never stands under
// the next file, where the import button would bring in the people of the first.
const HARNESS_CODE = `
import { createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createHashHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { ImportConsole } from '/apps/web/src/features/import/ui/import-console.tsx';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const root = createRootRoute({ component: Outlet });
const app = createRoute({ getParentRoute: () => root, id: 'app', component: Outlet });
const page = createRoute({ getParentRoute: () => app, path: '/people/import', validateSearch: (s) => s, component: ImportConsole });
const people = createRoute({ getParentRoute: () => app, path: '/people', component: Outlet });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([page, people])]), history: createHashHistory() });
createRoot(document.getElementById('root')).render(
  createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
    createElement(RouterProvider, { router })));
`;

/** Each reading is a run of its own, with a sheet named after it; the second sheet waits to be read as well. */
const read = (n: number) => ({
  run_id: `run-${n}`, input_rows: 1, candidate_rows: 1, preserved_rows: 0, sealed_identities: 0, sheets_needing_mapping: 0, sample_rows: [], columns: [], available_targets: ["name"],
  sheets: [
    { name: `Sheet ${n}`, rows: 1, header_row: 1, status: "mapped", needs_confirmation: false, columns: [{ column: "A", label: "Name", target: "name", source: "remembered" }] },
    { name: "Left out", rows: 1, status: "skipped", source: "remembered", needs_confirmation: false },
  ],
});
const checkOf = (run_id: string) => ({
  run_id, dry_run_digest: `digest of ${run_id}`, insert_candidates: 1, update_candidates: 0, unchanged_rows: 0, excluded_rows: 0, unsettled_rows: 0, companies: [], decisions: {}, remembered: [], auto_mapped: [],
  employment_type_empty_rows: 0, phone_unstored_rows: 0, unplaced: { rows: 0, by_reason: {} }, review: { count: 0, blocking: 0, items: [], groups: [] },
  rows: [{ source_key: "Sheet:2", sheet: "Sheet", row: 2, outcome: "insert", name: `Person of ${run_id}` }],
});

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("import-abandoned-file", HARNESS_CODE);
}, 60_000);
afterAll(() => h?.close());

test.each(["check", "reading"] as const)("a %s that ends after another file was chosen changes nothing on that file's page", async (asked) => {
  let reads = 0;
  const ended: string[] = [];
  const applied: unknown[] = [];
  let hold = false;
  const held: (() => Promise<void>)[] = [];
  /** Answers at once, or when the test says so; an answer to a request that the page ended goes nowhere. */
  const answer = (route: Route, json: object) => {
    const send = () => route.fulfill({ json }).catch(() => undefined);
    if (!hold) return send();
    held.push(send);
  };
  const runOf = (route: Route) => new URL(route.request().url()).pathname.split("/").at(-2)!;
  await dropRoutes(h.page);
  await h.page.route("**/api/v1/**", (route) => route.fulfill({ json: { items: [] } }));
  await h.page.route("**/api/v1/employees/import/preview", (route) => answer(route, read(++reads)));
  await h.page.route("**/api/v1/employees/import/*/dry-run", (route) => answer(route, checkOf(runOf(route))));
  await h.page.route("**/api/v1/employees/import/*/apply", (route) => {
    applied.push([runOf(route), route.request().postDataJSON().dry_run_digest]);
    return route.fulfill({ status: 409, json: { code: "conflict", message: "conflict" } });
  });
  const pasted = h.page.getByRole("textbox", { name: t("setup.paste.input") });
  const sheet = (n: number) => h.page.getByRole("heading", { name: new RegExp(`^Sheet ${n} `) });
  const load = async () => {
    await pasted.fill("Name\nSynthetic One");
    await h.page.getByRole("button", { name: t("import.preview") }).click();
  };
  // The same address again would only move the hash: each case starts from a new page.
  await h.page.goto("about:blank");
  await openBrowserTestPage(h.page, `${h.url}#/people/import?mode=paste`, pasted);
  await load();
  await expect(sheet(1)).toBeVisible();

  hold = true;
  h.page.on("requestfailed", (request) => ended.push(request.url()));
  await h.page.getByRole("button", { name: asked === "check" ? t("import.dryRun") : t("importSheet.unskip", { name: "Left out" }), exact: true }).click();
  await expect.poll(() => held.length).toBe(1);
  await h.page.getByRole("button", { name: t("import.otherFile"), exact: true }).click();
  await expect(pasted).toBeVisible();
  hold = false;
  const next = reads + 1;
  await load();
  await expect(sheet(next)).toBeVisible();
  // The late answer has nobody left to go to: the request ended when its file was left.
  await held[0]!();
  await expect.poll(() => ended).toHaveLength(1);
  await expect(sheet(next)).toBeVisible();
  await h.page.getByRole("button", { name: t("import.dryRun"), exact: true }).click();
  await expect(h.page.getByText(`Person of run-${next}`).first()).toBeVisible();
  await h.page.getByRole("button", { name: t("import.apply", { insert: 1, update: 0 }), exact: true }).click();
  await expect.poll(() => applied).toEqual([[`run-${next}`, `digest of run-${next}`]]);
}, 60_000);
