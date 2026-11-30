// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { caseQuery } from "../api";
import { ExitCasePage } from "./exit-page";

vi.mock("@tanstack/react-router", async (original) => ({
  ...await original<typeof import("@tanstack/react-router")>(),
  getRouteApi: () => ({ useParams: () => ({ id: "case" }), useSearch: () => ({}), useNavigate: () => () => {} }),
}));
vi.mock("../../../experience/dom", async (original) => ({ ...await original<typeof import("../../../experience/dom")>(), useActiveExperienceId: () => "console" }));
beforeAll(() => loadCatalog("ko"));

test("the exit case holds its facts rail beside the document while its other reads settle", async () => {
  // Only the case is read; access and the trail are still pending.
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  await client.fetchQuery({ ...caseQuery("case"), queryFn: async () => ({ id: "case", employee_id: "person", employee_name: "Test Person", status: "REPORTED", effective_exit_date: "2026-10-25", next_actions: [] }) });
  const router = createRouter({ routeTree: createRootRoute({ component: ExitCasePage }), history: createMemoryHistory() });
  await router.load();
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  const rail = html.match(new RegExp(`<section aria-label="${t("exit.facts")}"[^>]*>.*?</section>`))?.[0];
  expect(rail, "the facts rail").toBeDefined();
  expect(rail).toContain(`aria-label="${t("common.loading")}"`);
  expect(html).toContain('data-read-layout="record"');
});
