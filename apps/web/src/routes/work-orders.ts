// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import { app, screen } from "./app";
import { workOrderAccess, workPlanAccess } from "./route-reads";
const orders = createRoute({
  getParentRoute: () => app,
  path: "/work-orders",
  staticData: { access: workOrderAccess, floorplan: "P-03", pattern: "worklist" },
  component: lazyRouteComponent(
    screen(() => import("../features/work-orders/ui/orders")),
    "WorkOrders",
  ),
});
const order = createRoute({
  getParentRoute: () => app,
  path: "/work-orders/$workOrderId",
  staticData: { access: workOrderAccess, floorplan: "P-02", pattern: "record" },
  component: lazyRouteComponent(
    screen(() => import("../features/work-orders/ui/order")),
    "WorkOrderRecord",
  ),
});
const plans = createRoute({
  getParentRoute: () => app,
  path: "/work-plans",
  staticData: { access: workPlanAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(
    screen(() => import("../features/work-orders/ui/plans")),
    "WorkPlans",
  ),
});
export const workOrderRoutes = [orders, order, plans] as const;
