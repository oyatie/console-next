import { alternativeRouteAccess } from "./route-reads";
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import type { AttendanceSearch } from "../features/attendance/ui/attendance-page";
import { app, gridDays, screen, str } from "./app";
import { ahead } from "../lib/chunk-guard";

const VIEWS = ["calendar", "types", "crews", "holidays", "public"] as const;
const KINDS = ["LEGAL_ENTITY", "WORKPLACE", "DEPARTMENT", "CREW", "PERSON"] as const;
const TABS = ["month", "day", "week", "schedule", "overtime", "issues", "close", "import", "leave"] as const;
const CLOCK = /^([01]\d|2[0-3]):[0-5]\d$/;
const ISO = /^\d{4}-\d{2}-\d{2}$/;

// attendance (decision #22): the tab (month grid by default, day board, work schedule), scope, month or day and an open person card live in
// the URL so a link reopens the same view.
const attendance = createRoute({
  getParentRoute: () => app,
  path: "/attendance", staticData: { access: alternativeRouteAccess["/attendance"], floorplan: "P-03", pattern: "month-grid" },
  validateSearch: (s: Record<string, unknown>): AttendanceSearch => ({
    view: VIEWS.find((v) => v === s.view),
    kind: KINDS.find((k) => k === s.kind),
    id: str(s.id),
    month: typeof s.month === "string" && /^\d{4}-\d{2}$/.test(s.month) ? s.month : undefined,
    tab: TABS.find((x) => x === s.tab),
    date: typeof s.date === "string" && ISO.test(s.date) ? s.date : undefined,
    at: typeof s.at === "string" && CLOCK.test(s.at) ? s.at : undefined,
    wp: str(s.wp),
    unit: str(s.unit),
    person: str(s.person),
    detail: s.detail === true || s.detail === "1" ? true : undefined,
    issues: s.issues === true || s.issues === "1" ? true : undefined,
    mark: str(s.mark),
    ...gridDays(s),
    unscheduled: s.unscheduled === true || s.unscheduled === "1" ? true : undefined,
  }),
  // The tab's script comes beside the page's and not after it, and already when a tab is pointed at. The table of the
  // tabs is a file of its own: it names every script of attendance, which nobody needs on the first page of the app.
  beforeLoad: ({ search }) => void ahead(() => import("./attendance-tabs").then(tabs => tabs.firstPicture(search))),
  component: lazyRouteComponent(screen(() => import("./attendance-screen")), "AttendanceScreen"),
});

export const attendanceRoutes = [attendance];
