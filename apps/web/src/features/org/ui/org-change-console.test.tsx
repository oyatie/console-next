// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { changeQuery } from "../api";
import { OrgChange } from "./org-change-record";
import { unitsQuery } from "../../../reference/org/api";

vi.mock("../../../experience/dom", async original => ({
  ...await original<typeof import("../../../experience/dom")>(),
  useActiveExperienceId: () => "console",
}));

beforeAll(() => loadCatalog("ko"));
type Detail = components["schemas"]["OrgChangeDetail"];
const written: Detail = {
  id: "applied-change", code: "OC-2026-0001", kind: "REORG", status: "APPLIED",
  target: { kind: "ORG_UNIT", ref: "unit", label: "Platform team" },
  effectiveDate: "2026-12-01", reason: "Team restructure", headcount: 1, siteCount: 0, teamCount: 1,
  draftedBy: "drafter", draftedByName: "Synthetic HR", createdAt: "2026-12-01T00:10:00Z", updatedAt: "2026-12-01T00:10:00Z",
  proposal: [], approvalSteps: [], settlementItems: [], events: [],
};
const routed: Detail = {
  ...written, id: "routed-change", status: "IN_APPROVAL",
  approvalSteps: [{ id: "step-1", stepOrder: 1, roleKey: "hr", decision: "PENDING", decidedByName: null }],
};

async function render(record: Detail) {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  await client.fetchQuery({ ...changeQuery(record.id), queryFn: async () => record });
  await client.fetchQuery({ ...unitsQuery, queryFn: async () => ({ items: [] }) });
  const root = createRootRoute();
  const app = createRoute({ getParentRoute: () => root, id: "app" });
  const detail = createRoute({ getParentRoute: () => app, path: "/org/changes/$id", component: OrgChange });
  const router = createRouter({ routeTree: root.addChildren([app.addChildren([detail])]), history: createMemoryHistory({ initialEntries: [`/org/changes/${record.id}`] }) });
  await router.load();
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
  client.clear();
  return html;
}

// A change that is not routed (the default) is written and applied, never drafted for approval: its record names who wrote it.
test("an unrouted change's Console record says who wrote it, and nothing of an approval document", async () => {
  const html = await render(written);
  expect(html).toContain(written.reason);
  expect(html).toContain(t("orgChange.field.author"));
  expect(html).toContain(t("orgChange.field.writtenOn"));
  for (const term of [t("approvals.title"), t("approvals.field.requester"), t("approvals.field.requestedAt")]) expect(html, term).not.toContain(term);
});

test("a routed change's Console record keeps the approval document's drafter and drafting date", async () => {
  const html = await render(routed);
  expect(html).toContain(t("approvals.field.requester"));
  expect(html).toContain(t("approvals.field.requestedAt"));
  expect(html).not.toContain(t("orgChange.field.author"));
});
