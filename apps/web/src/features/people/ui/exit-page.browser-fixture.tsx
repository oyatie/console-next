// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { loadCatalog } from "@console/i18n";
import { authzQuery } from "../../../reference/authz/api";
import { caseQuery } from "../api";
import { ExitCasePage } from "./exit-page";
import "../../../app.css";

// The look under test (`console` or `baseline`), then the case page as Home's open link opens it: at the HQ step
// (`?act=` with no step opens it as the exit list's link does).
const search = new URLSearchParams(location.search);
document.documentElement.dataset.experience = search.get("look") ?? "console";
const act = search.get("act") ?? "confirm_exit_hq";
await loadCatalog("ko");
const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
// The case and the reader's grants have answered; the case's trail is read from the network, which the test holds.
await client.fetchQuery({ ...caseQuery("case"), queryFn: async () => ({ id: "case", employee_id: "person", employee_name: "Test Person", status: "HR_CONFIRMED", effective_exit_date: "2026-10-25", hr_confirmed_by: "someone-else", next_actions: [{ key: "confirm_exit_hq" }] }) as never });
await client.fetchQuery({ ...authzQuery, queryFn: async () => ({ capabilities: [{ feature: "exit_case_hq_confirm", permission: "allow", org_wide: true }] }) as never });
const root = createRootRoute();
const app = createRoute({ getParentRoute: () => root, id: "app" });
const exitCase = createRoute({ getParentRoute: () => app, path: "/people/exits/$id", component: ExitCasePage });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([exitCase])]), history: createMemoryHistory({ initialEntries: [act ? `/people/exits/case?act=${act}` : "/people/exits/case"] }) });
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
