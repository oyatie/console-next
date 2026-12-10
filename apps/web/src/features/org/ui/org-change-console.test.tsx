// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { changeQuery } from "../api";
import { OrgChange } from "./org-change-record";
import { unitsQuery } from "../../../reference/org/api";

const toggleState = vi.hoisted(() => ({ orgChrome: false }));
vi.mock("../../../lib/release-toggles", () => ({
  useReleaseToggle: (name: string) => name === "org-chrome" && toggleState.orgChrome,
}));
vi.mock("../../../experience/dom", async original => ({
  ...await original<typeof import("../../../experience/dom")>(),
  useActiveExperienceId: () => "console",
}));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  toggleState.orgChrome = false;
});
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

async function render(record: Detail, cached: Detail[] = []) {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
  for (const other of [record, ...cached]) await client.fetchQuery({ ...changeQuery(other.id), queryFn: async () => other });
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

// A redraft names the rejected change it replaces: the record links back to it, so the approver can read why it was rejected.
const rejected: Detail = { ...written, id: "rejected-change", code: "OC-2026-0001", status: "REJECTED" };
const redraft: Detail = { ...routed, id: "redraft-change", code: "OC-2026-0002", supersedesId: rejected.id };
const recordLinks = (html: string) => [...html.matchAll(/<a [^>]*href="\/org\/changes\/([^"?]+)"[^>]*>(.*?)<\/a>/g)].map(([, id, body]) => ({ id, text: body!.replace(/<[^>]+>/g, " ") }));

test("a redraft's Console record links to the rejected change it replaces, by that change's code", async () => {
  const links = recordLinks(await render(redraft, [rejected]));
  expect(links).toHaveLength(1);
  expect(links[0]!.id).toBe(rejected.id);
  expect(links[0]!.text).toContain(t("orgChange.supersedes", { code: rejected.code }));
});

test("until the replaced change is read, and for a change that replaces none, the record links to no other change", async () => {
  for (const html of [await render(redraft), await render(routed, [rejected])]) {
    expect(recordLinks(html)).toEqual([]);
    expect(html).toContain(t("approvals.related.title"));
  }
});

test("org-chrome toggle gates document kind label and state eyebrow", async () => {
  const offHtml = await render(routed);
  expect(offHtml).not.toContain(t("orgChange.docType", { kind: t("enum.orgChangeKind.REORG") }));
  expect(offHtml).not.toContain(t("orgChange.docState", { status: t("enum.orgChangeStatus.IN_APPROVAL") }));

  toggleState.orgChrome = true;
  const onHtml = await render(routed);
  expect(onHtml).toContain(t("orgChange.docType", { kind: t("enum.orgChangeKind.REORG") }));
  expect(onHtml).toContain(t("orgChange.docState", { status: t("enum.orgChangeStatus.IN_APPROVAL") }));
});
