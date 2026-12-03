// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
// oxlint-disable-next-line no-restricted-imports -- The fixture signs in as the case's HQ confirmer, as the shell would.
import { session } from "@console/api";
import { loadCatalog } from "@console/i18n";
import { authzQuery } from "../../../reference/authz/api";
import { caseQuery } from "../api";
import { lifecycleCaseQuery } from "../api/lifecycle-trail";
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
// `?reader` opens it HQ-confirmed, for a reader the test grants no settlement step, signed in as its HQ confirmer.
if (search.has("reader")) session.set({ access_token: `h.${btoa(JSON.stringify({ sub: "reader", org: "org" }))}.s`, token_type: "Bearer", refresh_expires_at: "2099-01-01T00:00:00Z", requires_passkey_setup: false, privacy_consent_accepted: true });
const hqConfirmed = { status: "HQ_CONFIRMED", reported_by_name: "Ops Account", reported_at: "2026-10-01T01:00:00Z", hr_confirmed_by_name: "Ops Account", hr_confirmed_at: "2026-10-02T01:00:00Z", hq_confirmed_by: "reader", hq_confirmed_by_name: "Exec Reader", hq_confirmed_at: "2026-10-03T01:00:00Z", next_actions: [{ key: "prepare_settlement" }, { key: "reject_exit" }] };
await client.fetchQuery({ ...caseQuery("case"), queryFn: async () => ({ id: "case", employee_id: "person", employee_name: "Test Person", status: "HR_CONFIRMED", effective_exit_date: "2026-10-25", hr_confirmed_by: "someone-else", next_actions: [{ key: "confirm_exit_hq" }], ...(search.has("reader") ? hqConfirmed : {}) }) as never });
await client.fetchQuery({ ...authzQuery, queryFn: async () => ({ capabilities: [{ feature: "exit_case_hq_confirm", permission: "allow", org_wide: true }] }) as never });
// What the event stream does when someone else acts: the case's next read answers with `patch`, and the trail is read again.
Object.assign(window, {
  exitCaseRead: (patch: object) => client.setQueryData(caseQuery("case").queryKey, (c: object | undefined) => ({ ...c, ...patch })),
  exitTrailRead: () => client.invalidateQueries({ queryKey: lifecycleCaseQuery("case").queryKey }),
});
const root = createRootRoute();
const app = createRoute({ getParentRoute: () => root, id: "app" });
const exitCase = createRoute({ getParentRoute: () => app, path: "/people/exits/$id", component: ExitCasePage });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([exitCase])]), history: createMemoryHistory({ initialEntries: [act ? `/people/exits/case?act=${act}` : "/people/exits/case"] }) });
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
