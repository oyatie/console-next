// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
// oxlint-disable-next-line no-restricted-imports -- The harness stands in for the person's passkey; the app sets it up before any slice.
import { configure } from "@console/api";
// oxlint-disable-next-line no-restricted-imports -- As above.
import { webPlatform } from "@console/api/web";
import { loadCatalog } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { filingsQuery, workplacesQuery, type FilingTask } from "../../../reference/statutory/api";
import { filingTask } from "../../../../../../e2e/mock/filings";
import { StatutoryConsole } from "./statutory-console";
import "../../../app.css";

await loadCatalog("ko");
configure({ ...webPlatform, passkeys: { get: async () => ({ id: "test-passkey" }), create: async () => null } });
document.documentElement.dataset.experience = "console";
const task = filingTask as FilingTask & { filing_obligation_id: string };
const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
await client.fetchQuery({ ...workplacesQuery(todayKst()), queryFn: async () => [{ id: task.workplace_id, name: "Head office", entity_name: "Example Co." }] });
/** The filings read answers again, listing the linked filing or not. */
const answer = (listed: boolean) => client.fetchQuery({ ...filingsQuery({ filing_id: task.filing_obligation_id, search: "" }), staleTime: 0,
  queryFn: async () => ({ items: listed ? [task] : [], pending: listed ? 1 : 0 }) });
/** A second filing, read before it is linked: following its link answers at once from the cache. */
const other = { ...task, event_id: "00000000-0000-4000-8000-000000008200", filing_obligation_id: "00000000-0000-4000-8000-000000008201", insurer: "NHIS" } as typeof task;
await client.fetchQuery({ ...filingsQuery({ filing_id: other.filing_obligation_id, search: "" }), queryFn: async () => ({ items: [other], pending: 1 }) });
/** Follows a filing's link on the open page, as a person's trail does. */
const link = (filing: string) => router.navigate({ to: "/statutory", search: { filing } });
const openRegister = (site: string) => router.navigate({ to: "/statutory", search: { tab: "register", site } });
Object.assign(window, { answer, link, openRegister, other: other.filing_obligation_id });
await answer(true);

const root = createRootRoute();
const app = createRoute({ getParentRoute: () => root, id: "app" });
const page = createRoute({ getParentRoute: () => app, path: "/statutory", validateSearch: (search: Record<string, unknown>) => search, component: () => <StatutoryConsole /> });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([page])]), history: createMemoryHistory({ initialEntries: [`/statutory?filing=${task.filing_obligation_id}`] }) });
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
