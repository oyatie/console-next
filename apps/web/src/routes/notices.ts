// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import { app, screen } from "./app";
import { noticeAccess } from "./route-reads";

const board = createRoute({
  getParentRoute: () => app, path: "/notices",
  staticData: { access: noticeAccess, floorplan: "P-01", pattern: "list-record" },
  component: lazyRouteComponent(screen(() => import("../features/notices/ui/board")), "NoticeBoard"),
});
const record = createRoute({
  getParentRoute: () => app, path: "/notices/$id",
  staticData: { access: noticeAccess, floorplan: "P-02", pattern: "record" },
  component: lazyRouteComponent(screen(() => import("../features/notices/ui/record")), "NoticeRecord"),
});
export const noticeRoutes = [board, record] as const;
