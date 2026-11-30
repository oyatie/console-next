// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ApprovalBox } from "../domain/inbox";
import { ApprovalBoxTabs } from "./approval-box-tabs";

beforeAll(() => loadCatalog("ko"));

test.each([
  ["pending", "/approvals", undefined],
  ["upcoming", "/approvals?box=upcoming", undefined],
  ["completed", "/approvals?box=completed&q=leave", "leave"],
  // An open document adds `sel`, so no tab matches the URL exactly: the box itself still marks its tab.
  ["upcoming", "/approvals?box=upcoming&sel=doc-1", undefined],
] as const)("the %s box marks only its own tab current", async (box: ApprovalBox, url, q) => {
  const root = createRootRoute();
  const approvals = createRoute({ getParentRoute: () => root, path: "/approvals", component: () => <ApprovalBoxTabs box={box} q={q} /> });
  const router = createRouter({ routeTree: root.addChildren([approvals]), history: createMemoryHistory({ initialEntries: [url] }) });
  await router.load();
  const html = renderToStaticMarkup(<RouterProvider router={router} />);
  expect(html.match(/aria-current="page"/g)).toHaveLength(1);
  expect(html).toMatch(new RegExp(`aria-current="page"[^>]*>${t(`approvals.box.${box}`)}<`));
});
