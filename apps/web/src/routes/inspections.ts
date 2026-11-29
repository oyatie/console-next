// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import { app, screen } from "./app";
import { inspectionRoundsAccess, inspectionSchedulesAccess } from "./route-reads";

const schedules = createRoute({
  getParentRoute: () => app, path: "/inspections",
  staticData: { access: inspectionSchedulesAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(screen(() => import("../features/inspections/ui/schedules")), "InspectionSchedules"),
});
const assignments = createRoute({
  getParentRoute: () => app, path: "/me/inspections",
  staticData: { access: inspectionRoundsAccess, floorplan: "P-03", pattern: "worklist" },
  component: lazyRouteComponent(screen(() => import("../features/inspections/ui/schedules")), "MyInspections"),
});
export const inspectionRoutes = [schedules, assignments] as const;
