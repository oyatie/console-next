// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { loadCatalog } from "@console/i18n";
import { SalesListings } from "./listings";
import { SalesInquiries } from "./inquiries";
import "../../../app.css";

document.documentElement.dataset.experience =
  new URLSearchParams(location.search).get("view") === "console" ? "console" : "baseline";
await loadCatalog("en");
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
const root = createRootRoute();
const app = createRoute({ getParentRoute: () => root, id: "app" });
const listing = createRoute({ getParentRoute: () => app, path: "/sales/listings", component: SalesListings });
const inquiry = createRoute({
  getParentRoute: () => app,
  path: "/sales/inquiries",
  component: SalesInquiries,
});
const router = createRouter({
  routeTree: root.addChildren([app.addChildren([listing, inquiry])]),
  history: createMemoryHistory({ initialEntries: [location.pathname] }),
});
createRoot(document.getElementById("root")!).render(
  <QueryClientProvider client={client}>
    <RouterProvider router={router} />
  </QueryClientProvider>,
);
