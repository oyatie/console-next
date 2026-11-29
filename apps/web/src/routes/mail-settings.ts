// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoute, lazyRouteComponent } from "@tanstack/react-router";
import { app, screen } from "./app";
import { mailSettingsAccess } from "./route-reads";

export const mailSettingsRoute = createRoute({
  getParentRoute: () => app, path: "/settings/mail",
  staticData: { access: mailSettingsAccess, floorplan: "P-05", pattern: "settings" },
  component: lazyRouteComponent(screen(() => import("../features/mail/ui/settings")), "MailSettings"),
});
