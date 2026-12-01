// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { loadCatalog } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { filingsQuery, workplacesQuery, type FilingTask } from "../../../reference/statutory/api";
import { filingTask } from "../../../../../../e2e/mock/filings";
import { StatutoryConsole } from "./statutory-console";
import "../../../app.css";

await loadCatalog("ko");
document.documentElement.dataset.experience = "console";
const task = filingTask as FilingTask & { filing_obligation_id: string };
const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
await client.fetchQuery({ ...workplacesQuery(todayKst()), queryFn: async () => [{ id: task.workplace_id, name: "Head office", entity_name: "Example Co." }] });
/** The filings read answers again, listing the linked filing or not. */
const answer = (listed: boolean) => client.fetchQuery({ ...filingsQuery({ filing_id: task.filing_obligation_id, search: "" }), staleTime: 0,
  queryFn: async () => ({ items: listed ? [task] : [], pending: listed ? 1 : 0 }) });
Object.assign(window, { answer });
await answer(true);

const root = createRootRoute();
const app = createRoute({ getParentRoute: () => root, id: "app" });
const page = createRoute({ getParentRoute: () => app, path: "/statutory", validateSearch: (search: Record<string, unknown>) => search, component: () => <StatutoryConsole baseline={() => null} /> });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([page])]), history: createMemoryHistory({ initialEntries: [`/statutory?filing=${task.filing_obligation_id}`] }) });
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
