// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { i18n, loadCatalog } from "@console/i18n";
import { EntityExits } from "./close-entity-exits";
import "../../../app.css";

await loadCatalog("en");
i18n.set("en");
const client = new QueryClient({ defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } } });
// The progress line links to the exits list, so the page needs a router.
const router = createRouter({
  routeTree: createRootRoute({ component: () => <main><EntityExits entityId="entity" count={2} /></main> }),
  history: createMemoryHistory({ initialEntries: ["/"] }),
});

createRoot(document.getElementById("root")!).render(
  <QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>,
);
