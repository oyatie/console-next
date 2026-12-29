// SPDX-License-Identifier: LicenseRef-Proprietary
import { Suspense } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { loadCatalog } from "@console/i18n";
import { invalidatePaths } from "../../../lib/query";
import { todayKst } from "../../../lib/pure/today";
import { useKeys } from "../../../lib/react/use-keys";
import { monthGridPages, treeQuery } from "../api";
import { PersonPage } from "./attendance-page";
import { MonthTab } from "./month-tab";
import { OvertimeTab } from "./overtime-tab";
import "../../../app.css";

await loadCatalog("ko");
const query = new URLSearchParams(location.search);
document.documentElement.dataset.experience = "console";
const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
await client.fetchQuery({ ...treeQuery(), queryFn: async () => ({ date: "2026-12-01", nodes: [{ kind: "WORKPLACE" as const, id: "00000000-0000-4000-8000-0000000000a1", name: "Head office", people: 2 }], people_total: 2, people_unscheduled: 0, holidays_loaded: true }) });
// `?today`: the tab opens on the browser clock's month, the only one read yet, as on a person's first visit.
const today = query.has("today");
// The months as this tab last read them (the server's first answers): the one it opens on and the one before.
await Promise.all((today ? [todayKst().slice(0, 7)] : ["2026-12", "2026-11"]).map((m) => client.prefetchInfiniteQuery(monthGridPages(m))));
// `?late=owed`: the days clocked after a close were listed before, over everybody.
const late = query.get("late");
if (late === "owed") await client.prefetchInfiniteQuery(monthGridPages("2026-12", undefined, undefined, undefined, late));
// What a command (a schedule assigned) does to every month: re-read now if shown, else marked stale.
const changeMonth = () => invalidatePaths(client, ["/api/v1/attendance/month"]);
// `?arrival=changed`: the month changed while no screen showed it.
if (query.get("arrival") === "changed") await Promise.all(changeMonth());
Object.assign(window, { changeMonth });

// `?row=…&from=…&to=…`: the tab opened by a link to a person's days.
const named = query.has("row") ? `&row=${query.get("row")}&from=${query.get("from")}&to=${query.get("to")}` : "";

const root = createRootRoute();
const app = createRoute({ getParentRoute: () => root, id: "app" });
const attendance = createRoute({ getParentRoute: () => app, path: "/attendance", validateSearch: (s: Record<string, unknown>) => s, component: Screen });
const elsewhere = createRoute({ getParentRoute: () => app, path: "/people", component: () => null });
export function Screen() {
  // The window's search, which is not drawn here.
  useKeys({ "shell.search": () => { document.body.dataset.search = "asked"; } });
  const { person, tab } = attendance.useSearch();
  if (person) return <Suspense><PersonPage /></Suspense>;
  return tab === "overtime" ? <OvertimeTab /> : <MonthTab />;
}
const router = createRouter({
  routeTree: root.addChildren([app.addChildren([attendance, elsewhere])]),
  history: createMemoryHistory({ initialEntries: [today ? "/attendance?tab=month" : `/attendance?tab=month&month=2026-12${named}`] }),
});
// The top menu's link names no month.
Object.assign(window, { openMenu: (search = {}) => router.navigate({ to: "/attendance", search }), leave: () => router.navigate({ to: "/people" }), go: (n: number) => router.history.go(n) });
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
