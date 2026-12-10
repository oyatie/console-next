// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent, notFound } from "@tanstack/react-router";
import { released, releaseTogglesRead } from "../lib/release-toggles";
import { app, screen } from "./app";
import { notificationsAccess } from "./route-reads";

export const notificationsRoute = createRoute({
  getParentRoute: () => app, path: "/notifications",
  staticData: { access: notificationsAccess, floorplan: "P-01", pattern: "list-record" },
  // The center ships dark: until a deployment releases it, the path is no page at all.
  beforeLoad: async () => {
    await releaseTogglesRead;
    if (!released("notification-center")) throw notFound();
  },
  component: lazyRouteComponent(screen(() => import("../features/notifications/ui/center")), "NotificationCenter"),
});
