// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { unitsQuery } from "../../../reference/org/api";
import { changeQuery } from "../api";
import { OrgChange } from "./org-change-record";

vi.mock("../../../experience/dom", async original => ({ ...await original<typeof import("../../../experience/dom")>(), useActiveExperienceId: () => "console" }));
beforeAll(() => loadCatalog("ko"));

type Detail = components["schemas"]["OrgChangeDetail"];
const written: Detail = {
  id: "change", code: "OC-2026-0001", kind: "REORG", status: "APPLIED", target: { kind: "ORG_UNIT", ref: "unit", label: "Platform team" },
  effectiveDate: "2026-12-01", reason: "Team restructure", headcount: 1, siteCount: 0, teamCount: 1,
  draftedBy: "drafter", draftedByName: "Synthetic HR", createdAt: "2026-12-01T00:10:00Z", updatedAt: "2026-12-01T00:10:00Z",
  proposal: [], approvalSteps: [], settlementItems: [], events: [],
};
const items = [{ id: "plant", name: "North plant", kind: "SITE", headcount: 0 }];

async function render(record: Detail) {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  await client.fetchQuery({ ...changeQuery(record.id), queryFn: async () => record });
  await client.fetchQuery({ ...unitsQuery, queryFn: async () => ({ items }) as never });
  const root = createRootRoute();
  const app = createRoute({ getParentRoute: () => root, id: "app" });
  const page = createRoute({ getParentRoute: () => app, path: "/org/changes/$id", component: OrgChange });
  const router = createRouter({ routeTree: root.addChildren([app.addChildren([page])]), history: createMemoryHistory({ initialEntries: [`/org/changes/${record.id}`] }) });
  await router.load();
  return renderToStaticMarkup(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

test("a date that failed is said by its step, its box and its history, not again by a chip and the foot", async () => {
  const failed = { ...written, id: "failed", status: "APPROVED" as const, refused: true, events: [{ at: "2026-12-01T00:05:00Z", actor: "system", actorName: null, action: "effectuate.refused", reason: "raw", reasonCode: "ORG_UNIT_UNAVAILABLE" }] };
  const html = await render(failed);
  expect(html).toContain(t("orgChange.rail.refused", { date: fmtDate(failed.effectiveDate) }));
  expect(html).not.toContain(`>${t("orgChange.status.refused")}<`);
  expect(html).not.toContain(`>${t("enum.orgChangeStatus.APPROVED")}<`);
  const waiting = await render({ ...failed, id: "waiting", refused: undefined, events: [] });
  expect(waiting).toContain(`>${t("enum.orgChangeStatus.APPROVED")}<`);
});

test("a new department is told by its name and its place, with no tree of a before", async () => {
  const change = (parentId: string | null = null): Detail => ({ ...written, id: `new-${parentId}`, status: "DRAFT", kind: "NEW", target: { kind: "ORG_UNIT", ref: "new", label: "Care team" }, proposal: [{ op: "CREATE_ORG_UNIT", kind: "TEAM", name: "Care team", parentId }] });
  const placed = await render(change("plant"));
  expect(placed).toContain(t("org.change.op.CREATE_ORG_UNIT", { kind: t("enum.unitKind.TEAM"), parent: "North plant", name: "Care team" }));
  expect(placed).toContain(`>${t("orgChange.after")}</caption>`);
  expect(placed).not.toContain(`>${t("orgChange.before")}</caption>`);
  const top = await render(change());
  expect(top).toContain(t("org.change.op.CREATE_ORG_UNIT.top", { kind: t("enum.unitKind.TEAM"), name: "Care team" }));
  expect(top).not.toContain(`>${t("orgChange.after")}</caption>`);
});
