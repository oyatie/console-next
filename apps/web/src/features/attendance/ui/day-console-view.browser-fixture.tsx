// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { loadCatalog } from "@console/i18n";
import { DayConsoleView } from "./day-console-view";
import "../../../app.css";

await loadCatalog("ko");
document.documentElement.dataset.experience = "console";
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
const root = createRootRoute();
const app = createRoute({ getParentRoute: () => root, id: "app" });
const asked = new URLSearchParams(location.search);
// `slow`: how long the page takes to follow its address.
const follow = () => new Promise<void>(done => setTimeout(done, Number(asked.get("slow") ?? 0)));
const attendance = createRoute({ getParentRoute: () => app, path: "/attendance", beforeLoad: follow, validateSearch: (s: Record<string, unknown>) => s, component: () => <DayConsoleView /> });
const router = createRouter({
  routeTree: root.addChildren([app.addChildren([attendance])]),
  history: createMemoryHistory({ initialEntries: [`/attendance?tab=day&date=${asked.get("date") ?? "2026-11-16"}`] }),
});
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
