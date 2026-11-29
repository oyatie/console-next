// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import { app, screen } from "./app";
import { pollsAccess } from "./route-reads";

export const pollsRoute = createRoute({
  getParentRoute: () => app, path: "/polls",
  staticData: { access: pollsAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(screen(() => import("../features/polls/ui/polls")), "PollsPage"),
});
