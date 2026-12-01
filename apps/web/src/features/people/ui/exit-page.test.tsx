// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { authzQuery } from "../../../reference/authz/api";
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

/** The Console case page's markup with the case read, and the reader's grants as given (`undefined`: still pending). */
async function drawCase(capabilities?: readonly { feature: string; permission: string; org_wide: boolean }[]) {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  await client.fetchQuery({ ...caseQuery("case"), queryFn: async () => ({ id: "case", employee_id: "person", employee_name: "Test Person", status: "REPORTED", effective_exit_date: "2026-10-25", next_actions: [] }) });
  if (capabilities) await client.fetchQuery({ ...authzQuery, queryFn: async () => ({ capabilities }) as never });
  const router = createRouter({ routeTree: createRootRoute({ component: ExitCasePage }), history: createMemoryHistory() });
  await router.load();
  return renderToStaticMarkup(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

// The head's links follow the reader's grants: back to the exit list or to Home, and on to the person's record. Drawn
// before the grants are known, a reader who may use the list sees Home turn into it and the record link push in beside.
test("the exit case's head draws its grant-led links only once the reader's grants are known", async () => {
  const pending = await drawCase();
  expect(pending).not.toContain(`>${t("home.title")}</a>`);
  expect(pending).not.toContain(`>${t("exit.list.title")}</a>`);
  const known = await drawCase([
    { feature: "exit_case_hq_confirm", permission: "allow", org_wide: true },
    { feature: "employee_directory_read", permission: "allow", org_wide: true },
  ]);
  expect(known).toContain(`>${t("exit.list.title")}</a>`);
  expect(known).toContain(`>${t("exit.page.employee", { name: "Test Person" })}</a>`);
  expect(known).not.toContain(`>${t("home.title")}</a>`);
});
