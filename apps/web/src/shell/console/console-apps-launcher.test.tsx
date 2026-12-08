// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { partitionNavLinks, TENANT_NAV, type NavLink } from "../nav";
import { ConsoleAppsLauncher } from "./console-apps-launcher";

beforeAll(() => loadCatalog("ko"));

async function renderLauncher(links: readonly NavLink[], activeTo?: string) {
  const root = createRootRoute();
  const page = createRoute({
    getParentRoute: () => root,
    path: "/",
    component: () => <ConsoleAppsLauncher links={links} activeTo={activeTo} />,
  });
  const router = createRouter({
    routeTree: root.addChildren([page]),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  await router.load();
  return renderToStaticMarkup(<RouterProvider router={router} />);
}

test("partitionNavLinks keeps the four flagship pillars in core and routes verticals to apps", () => {
  const all = TENANT_NAV.flatMap(hub => hub.links);
  const { core, apps } = partitionNavLinks(all);
  const corePaths = core.map(link => link.to);
  const appPaths = apps.map(link => link.to);

  for (const pillar of ["/", "/approvals", "/org", "/people", "/attendance", "/payroll", "/statutory", "/access", "/audit", "/settings"]) {
    expect(corePaths).toContain(pillar);
  }
  for (const vertical of ["/equipment", "/work-orders", "/sales/listings", "/evaluation", "/compliance", "/notices"]) {
    expect(appPaths).toContain(vertical);
    expect(corePaths).not.toContain(vertical);
  }
});

test("ConsoleAppsLauncher renders nothing when no vertical apps are enabled for the reader", async () => {
  const html = await renderLauncher([]);
  expect(html).toBe("");
});

test("ConsoleAppsLauncher renders a native popover trigger without ARIA menu semantics and marks the active app", async () => {
  const all = TENANT_NAV.flatMap(hub => hub.links);
  const { apps } = partitionNavLinks(all);
  const html = await renderLauncher(apps, "/equipment");

  expect(html).toContain('popover="auto"');
  expect(html).toMatch(/popovertarget=/i);
  expect(html).not.toContain('role="menu"');
  expect(html).not.toContain('aria-haspopup="menu"');
  expect(html).toContain('data-active="true"');
  expect(html).toContain('aria-current="page"');
  expect(html).toContain(t("shellRoutes.apps.operations"));
  expect(html).toContain(t("shellRoutes.apps.business"));
  expect(html).toContain(t("shellRoutes.apps.workspace"));
});
