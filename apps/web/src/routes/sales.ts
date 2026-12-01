// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import { app, screen } from "./app";
import { salesAccess } from "./route-reads";

const listings = createRoute({
  getParentRoute: () => app,
  path: "/sales/listings",
  staticData: { access: salesAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(
    screen(() => import("../features/sales/ui/listings")),
    "SalesListings",
  ),
});
const inquiries = createRoute({
  getParentRoute: () => app,
  path: "/sales/inquiries",
  staticData: { access: salesAccess, floorplan: "P-03", pattern: "worklist" },
  component: lazyRouteComponent(
    screen(() => import("../features/sales/ui/inquiries")),
    "SalesInquiries",
  ),
});
export const salesRoutes = [listings, inquiries] as const;
