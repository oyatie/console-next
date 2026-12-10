// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import type { MeAttendanceSearch } from "../features/me/ui/me-attendance-page";
import type { MeDeskSearch, MeDeskView } from "../features/me/ui/me-desk-page";
import { DISPATCH_OFFERS_MODULE } from "../reference/onboarding/domain/modules";
import { app, screen, str } from "./app";
import { calendarAccess, evaluationTasksAccess } from "./route-reads";

const DESK_VIEWS: readonly MeDeskView[] = ["overview", "attendance", "requests", "documents"];

const meAttendance = createRoute({
  getParentRoute: () => app,
  path: "/me/attendance",
  staticData: { access: "signed-in", floorplan: "P-02", pattern: "record" },
  validateSearch: (s: Record<string, unknown>): MeAttendanceSearch => ({
    month: typeof s.month === "string" && /^\d{4}-\d{2}$/.test(s.month) ? s.month : undefined,
    week: typeof s.week === "string" && /^\d{4}-\d{2}-\d{2}$/.test(s.week) ? s.week : undefined,
  }),
  component: lazyRouteComponent(screen(() => import("../features/me/ui/me-attendance-page")), "MeAttendancePage"),
});

const loadMeDesk = () => import("../features/me/ui/me-desk-page");
const meDesk = createRoute({
  getParentRoute: () => app,
  path: "/me/desk",
  staticData: { access: "signed-in", floorplan: "P-05", pattern: "settings" },
  validateSearch: (s: Record<string, unknown>): MeDeskSearch => ({
    view: DESK_VIEWS.find(v => v === s.view),
  }),
  component: lazyRouteComponent(screen(loadMeDesk), "MeDeskPage"),
});

const meDispatchOffers = createRoute({
  getParentRoute: () => app,
  path: "/me/dispatch-offers",
  staticData: { access: "signed-in", module: DISPATCH_OFFERS_MODULE, floorplan: "P-03", pattern: "worklist" },
  validateSearch: (s: Record<string, unknown>): { sel?: string } => ({ sel: str(s.sel) }),
  component: lazyRouteComponent(screen(loadMeDesk), "MeDispatchOffers"),
});

const meEvaluations = createRoute({
  getParentRoute: () => app,
  path: "/me/evaluations",
  staticData: { access: evaluationTasksAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(screen(() => import("../features/evaluation/ui/tasks")), "EvaluationTasks"),
});

const calendar = createRoute({
  getParentRoute: () => app,
  path: "/calendar",
  staticData: { access: calendarAccess, floorplan: "P-03", pattern: "month-grid" },
  component: lazyRouteComponent(screen(() => import("../features/calendar/ui/calendar-page")), "CalendarPage"),
});

export const meRoutes = [meAttendance, meDesk];
export const retiredMeRoutes = [meDispatchOffers, meEvaluations, calendar];
