// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import { app, screen } from "./app";
import { supportDeskAccess, supportIntakeAccess } from "./route-reads";

const desk = createRoute({
  getParentRoute: () => app, path: "/support",
  staticData: { access: supportDeskAccess, floorplan: "P-03", pattern: "worklist" },
  component: lazyRouteComponent(screen(() => import("../features/support-desk/ui/board")), "SupportDesk"),
});
const intake = createRoute({
  getParentRoute: () => app, path: "/support/request",
  staticData: { access: supportIntakeAccess, floorplan: "P-04", pattern: "form" },
  component: lazyRouteComponent(screen(() => import("../features/support-desk/ui/intake")), "CustomerRequest"),
});
export const supportDeskRoutes = [desk, intake] as const;
