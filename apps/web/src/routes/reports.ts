// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import { app, screen } from "./app";
import { diaryAccess, kpiAccess } from "./route-reads";

const kpi = createRoute({
  getParentRoute: () => app, path: "/reports/kpi",
  staticData: { access: kpiAccess, floorplan: "P-02", pattern: "register-totals" },
  component: lazyRouteComponent(screen(() => import("../features/reporting/ui/kpi")), "KpiReport"),
});
const diary = createRoute({
  getParentRoute: () => app, path: "/reports/work-diary",
  staticData: { access: diaryAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(screen(() => import("../features/reporting/ui/diary")), "WorkDiary"),
});
export const reportRoutes = [kpi, diary] as const;
