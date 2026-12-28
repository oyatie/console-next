// SPDX-License-Identifier: LicenseRef-Proprietary
import type { AttendanceSearch, Tab } from "../features/attendance/ui/attendance-page";

const page = () => import("../features/attendance/ui/attendance-page");
const overtime = () => import("../features/attendance/ui/overtime-tab");

/** The script of each tab, the ones pressed most first. */
export const tabs: Record<Tab, () => Promise<unknown>> = {
  month: () => Promise.all([page(), import("../features/attendance/ui/month-tab")]),
  day: () => import("../features/attendance/ui/day-tab"),
  overtime,
  week: overtime,
  leave: () => import("../features/attendance/ui/leave-console-view"),
  issues: () => import("../features/attendance/ui/issues-tab"),
  close: () => import("../features/attendance/ui/close-tab"),
  schedule: () => import("../features/attendance/ui/schedule-console-view"),
  import: () => import("../features/attendance/ui/import-console-view"),
};

/** What an address of attendance draws first. */
export const firstPicture = ({ person, tab = "month" }: AttendanceSearch) =>
  Promise.all([page(), person ? import("../features/attendance/ui/person-card") : tabs[tab]()]);
