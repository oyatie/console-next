// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import { app, screen } from "./app";
import { notificationsAccess } from "./route-reads";

export const notificationsRoute = createRoute({
  getParentRoute: () => app, path: "/notifications",
  staticData: { access: notificationsAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(screen(() => import("../features/notifications/ui/center")), "NotificationCenter"),
});
