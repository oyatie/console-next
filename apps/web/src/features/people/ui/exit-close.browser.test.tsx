// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { dropRoutes, openBrowserTestPage, startHarness } from "../../../lib/browser-test";

// The form opens with the case of a list, which never says that the exit took the ops account from the person.
const HARNESS_CODE = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { CloseForm } from '/apps/web/src/features/people/ui/exit-close.tsx';
import { queryDefaults } from '/apps/web/src/lib/react/query-defaults.ts';
import { STALE_TIME_MS } from '/apps/web/src/lib/freshness.ts';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ['/'] }) });
const client = new QueryClient({ defaultOptions: { queries: { staleTime: STALE_TIME_MS, ...queryDefaults } } });
const c = JSON.parse(new URLSearchParams(location.search).get('case'));
createRoot(document.getElementById('root')).render(e(RouterContextProvider, { router },
  e(QueryClientProvider, { client }, e(CloseForm, { c, reject: true, onClose: () => {}, onDone: () => {} }))));
`;

const LISTED = {
  id: "00000000-0000-4000-8000-000000000001", employee_id: "00000000-0000-4000-8000-000000000002", employee_name: "Ada",
  status: "HR_CONFIRMED", effective_exit_date: "2026-10-10", exit_event_state: "APPLIED", next_actions: [],
};

let h: Awaited<ReturnType<typeof startHarness>>;

beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("exit-close", HARNESS_CODE);
}, 60_000);

afterAll(() => h?.close());

/** Opens the form on the listed case; the read of the case itself answers with `read`. */
async function open(read: object) {
  let reads = 0;
  await dropRoutes(h.page);
  await h.page.route("**/api/v1/**", (r) => r.fulfill({ status: 404, json: { code: "not_found", message: "not found" } }));
  await h.page.route(`**/api/v1/hr/exit-cases/${LISTED.id}`, (r) => { reads++; return r.fulfill({ json: { ...LISTED, ...read } }); });
  await openBrowserTestPage(h.page, `${h.url}?case=${encodeURIComponent(JSON.stringify(LISTED))}`, h.page.getByRole("dialog"));
  await expect.poll(() => reads).toBe(1);
}

test("from a list, too, the closing form says that the ops account does not come back", async () => {
  await open({ ops_holding_ended: true });
  await expect(h.page.getByRole("dialog")).toContainText(t("exit.close.consequence.ops"));
}, 60_000);

test("nobody is told of an ops account the exit did not take", async () => {
  await open({});
  await expect(h.page.getByRole("dialog")).not.toContainText(t("exit.close.consequence.ops"));
}, 60_000);
