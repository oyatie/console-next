// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { ApprovalDocument, ApprovalItem } from "../api";
import { ApprovalDecisionPanel } from "./approval-decision-panel";
import { ApiError } from "../../../reference/authz/api";
import { MAX_BULK_APPROVALS } from "../present";
import { ConsoleApprovalSideView, ConsoleApprovalsTable } from "./approvals-console";
import { BulkOutcome } from "./bulk-outcome";

const released = vi.hoisted(() => ({ names: new Set<string>() }));

vi.mock("../../../lib/release-toggles", async (original) => ({
  ...(await original<typeof import("../../../lib/release-toggles")>()),
  useReleaseToggle: (name: string) => released.names.has(name),
}));

beforeAll(async () => {
  await loadCatalog("ko");
  await loadCatalog("en");
});

afterEach(() => {
  released.names.clear();
  i18n.set("ko");
  vi.useRealTimers();
});

async function renderInRouter(element: React.JSX.Element) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const root = createRootRoute();
  const page = createRoute({ getParentRoute: () => root, path: "/approvals", component: () => element });
  const detail = createRoute({ getParentRoute: () => root, path: "/approvals/$approvalId", component: () => null });
  const orgChange = createRoute({ getParentRoute: () => root, path: "/org/changes/$id", component: () => null });
  const router = createRouter({
    routeTree: root.addChildren([page, detail, orgChange]),
    history: createMemoryHistory({ initialEntries: ["/approvals"] }),
  });
  await router.load();
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
}

const eligibleItem: ApprovalItem = {
  id: "org_change:oc-1",
  box: "pending",
  document_no: "OC-2026-12",
  title: "Platform Team Split",
  summary: "Split platform team into core and data",
  source: { key: "org_change", label: "Organization change" },
  status: { key: "IN_APPROVAL", label: "In approval", tone: "info" },
  requester: { id: "u-req-1", name: "Kim Minho" },
  requested_at: "2026-12-01T01:00:00Z",
  due_at: "2026-12-08T09:00:00Z",
  revision: 1,
  delegated_from: { id: "u-exec", name: "Choi Director" },
  facts: [],
  route: [
    {
      id: "step-1",
      label: "Executive",
      assignee: "Lee Delegate",
      state: "current",
      decision: "PENDING",
    },
  ],
  viewer: { kind: "org_change", id: "oc-1" },
};

const stepUpItem: ApprovalItem = {
  ...eligibleItem,
  id: "org_change:oc-2",
  document_no: "OC-2026-09",
  title: "Org Restructure",
  due_at: "2026-12-12T09:00:00Z",
  delegated_from: null,
  step_up_required: true,
};

test("ConsoleApprovalsTable renders due dates, delegate badge, bulk bar when selectable, and no blind quick approve", async () => {
  released.names.add("approvals-return-bulk-print");
  vi.useFakeTimers();
  vi.setSystemTime(new Date("2026-12-09T03:00:00Z"));
  i18n.set("en");

  const html = await renderInRouter(
    <ConsoleApprovalsTable
      items={[eligibleItem, stepUpItem]}
      sel={eligibleItem.id}
      onSelect={() => {}}
      emptyTitle="Empty"
      selectable
      checkedIds={[eligibleItem.id]}
      onToggleCheck={() => {}}
      onToggleAll={() => {}}
      onBulkApprove={() => {}}
      onClearSelection={() => {}}
    />,
  );

  expect(html).toContain('data-selectable="true"');
  expect(html).toContain(t("approvals.col.dueAt"));
  expect(html).toContain(t("approvals.delegate.badge"));
  expect(html).toContain(t("approvals.delegate.for", { name: "Choi Director" }));
  expect(html).toContain("Lee Delegate");
  expect(html).toContain(t("approvals.bulk.approve"));
  expect(html).toContain(t("approvals.bulk.clear"));
  expect(html).toContain(t("approvals.select.row", { title: eligibleItem.title }));
  expect(html).not.toContain(t("approvals.select.row", { title: stepUpItem.title }));
  // Blind inline quick approve is removed; rows only link to the document view.
  expect(html).toContain(t("home.inbox.open"));
  // The only buttons are the bulk bar's: no row carries a decision of its own.
  const buttons = [...html.matchAll(/<button\b[^>]*>(.*?)<\/button>/g)].map(m => m[1]!.replace(/<[^>]+>/g, ""));
  expect(buttons).toEqual([t("approvals.bulk.clear"), t("approvals.bulk.approve")]);

  // When selectable is false (default-off toggle), bulk checkboxes and bar stay hidden.
  const gatedOffHtml = await renderInRouter(
    <ConsoleApprovalsTable
      items={[eligibleItem]}
      sel={eligibleItem.id}
      onSelect={() => {}}
      emptyTitle="Empty"
    />,
  );
  expect(gatedOffHtml).not.toContain(t("approvals.select.all"));
  expect(gatedOffHtml).not.toContain(t("approvals.select.row", { title: eligibleItem.title }));
  expect(gatedOffHtml).not.toContain(t("approvals.bulk.approve"));
});

test("with the return, bulk and print release off, the list has no due column and no delegate badge", async () => {
  i18n.set("en");
  const actedFor = { ...eligibleItem, route: [{ ...eligibleItem.route[0]!, acted_as_delegate_for: { id: "u-hr", name: "Han Manager" } }] };
  const html = await renderInRouter(
    <ConsoleApprovalsTable items={[actedFor]} sel={eligibleItem.id} onSelect={() => {}} emptyTitle="Empty" />,
  );
  const headers = [...html.matchAll(/<th\b[^>]*>(.*?)<\/th>/g)].map(m => m[1]!.replace(/<[^>]+>/g, ""));
  expect(headers).toContain(t("approvals.col.status"));
  expect(headers).not.toContain(t("approvals.col.dueAt"));
  expect(html).not.toContain(`>${t("approvals.delegate.badge")}<`);
  expect(html).not.toContain(t("approvals.delegate.for", { name: "Choi Director" }));
  expect(html).not.toContain(t("approvals.delegate.for", { name: "Han Manager" }));
});

test("a request made before nine in the morning shows the day it was made in Seoul", async () => {
  const early = { ...eligibleItem, requested_at: "2026-12-23T16:12:00Z" };
  const html = await renderInRouter(
    <ConsoleApprovalsTable items={[early]} sel={early.id} onSelect={() => {}} emptyTitle="Empty" />,
  );
  expect(/<time[^>]*>(.*?)<\/time>/.exec(html)?.[1]).toBe(fmtDate("2026-12-24"));
});

test("ConsoleApprovalSideView renders delegate chip, acted_as_delegate_for step, and org-change viewer link", async () => {
  i18n.set("en");
  const doc: ApprovalDocument = {
    ...eligibleItem,
    facts: [{ key: "effective_date", label: "Effective date", value: "2026-12-31" }],
    route: [
      {
        id: "step-0",
        label: "HR",
        assignee: "Park Proxy",
        state: "done",
        decision: "APPROVED",
        decided_at: "2026-12-05T02:00:00Z",
        acted_as_delegate_for: { id: "u-hr", name: "Han Manager" },
      },
      {
        id: "step-1",
        label: "Executive",
        assignee: "Lee Delegate",
        state: "current",
        decision: "PENDING",
      },
    ],
    body: [{ key: "proposal-0", label: "Proposed change", value: "Split Platform team" }],
    revision: 1,
    fingerprint: "fp-1",
    consequence: "final",
    opinion_max: 500,
    my_actions: { kind: "none" },
  };

  // Delegate marks wait for the return, bulk and print release, like the list's.
  const off = await renderInRouter(<ConsoleApprovalSideView document={doc} />);
  expect(off).not.toContain(t("approvals.delegate.for", { name: "Choi Director" }));
  expect(off).not.toContain(t("approvals.delegate.for", { name: "Han Manager" }));
  released.names.add("approvals-return-bulk-print");
  const html = await renderInRouter(<ConsoleApprovalSideView document={doc} />);
  expect(html).toContain(t("approvals.delegate.for", { name: "Choi Director" }));
  expect(html).toContain(t("approvals.delegate.for", { name: "Han Manager" }));
  expect(html).toContain("/org/changes/oc-1");
  // Print-only stamp box must NEVER render on screen.
  expect(html).not.toContain(t("approvals.print.stampBox"));
});

test("a step nobody is named for yet says who decides it once", async () => {
  i18n.set("en");
  const doc: ApprovalDocument = {
    ...eligibleItem, delegated_from: null, route: [{ id: "step-1", label: "Authorized approver", assignee: "", state: "current", decision: "PENDING" }],
    body: [], revision: 1, fingerprint: "fp-1", consequence: "", opinion_max: 0, my_actions: { kind: "none" },
  };
  const html = await renderInRouter(<ConsoleApprovalSideView document={doc} />);
  expect(html.match(/Authorized approver/g)).toHaveLength(1);
});

test("ApprovalDecisionPanel hides return action when approvals-return-bulk-print toggle is off", async () => {
  i18n.set("en");
  const doc: ApprovalDocument = {
    ...eligibleItem,
    body: [],
    // A first submission whose first step is decided.
    revision: 2,
    submission: 1,
    fingerprint: "fp-2",
    consequence: "final",
    opinion_max: 500,
    my_actions: {
      kind: "approve",
      reject: { consequence: "request_ends", reason_domain: "org_change_reject" },
      return: { consequence: "back_to_drafter", reason_domain: "approval_return" },
    },
  };
  const html = await renderInRouter(<ApprovalDecisionPanel document={doc} />);
  expect(html).toContain(t("uiApprovalCard.reject"));
  expect(html).not.toContain(t("uiApprovalCard.return"));
  expect(html).toContain(t("approvals.viewer.revision", { revision: 1 }));
});

test("the bulk bar says the batch limit once the selection reaches it, and a row without a revision has no box", async () => {
  i18n.set("en");
  const rows = Array.from({ length: MAX_BULK_APPROVALS + 1 }, (_, i) => ({ ...eligibleItem, id: `org_change:cap-${i}`, title: `Change ${i}`, delegated_from: null }));
  const noRevision = { ...eligibleItem, id: "org_change:no-revision", title: "Unversioned change", revision: undefined, delegated_from: null };
  const table = (checkedIds: string[]) => renderInRouter(
    <ConsoleApprovalsTable
      items={[...rows, noRevision]}
      onSelect={() => {}}
      emptyTitle="Empty"
      selectable
      checkedIds={checkedIds}
      onToggleCheck={() => {}}
      onToggleAll={() => {}}
      onBulkApprove={() => {}}
    />,
  );
  const cap = t("approvals.bulk.cap", { max: MAX_BULK_APPROVALS });
  const full = await table(rows.slice(0, MAX_BULK_APPROVALS).map(row => row.id));
  expect(full).toContain(cap);
  expect(full).toContain(t("approvals.bulk.selected", { count: MAX_BULK_APPROVALS }));
  // Select all reads as done at the limit, so the header box can clear the selection again.
  expect(full).toContain(`<input type="checkbox" aria-label="${t("approvals.select.all")}" checked=""/>`);
  expect(full).not.toContain(t("approvals.select.row", { title: noRevision.title }));
  const partial = await table([rows[0]!.id]);
  expect(partial).not.toContain(cap);
  expect(partial).not.toContain(`<input type="checkbox" aria-label="${t("approvals.select.all")}" checked=""/>`);
});

test("a bulk approval names refused items as the list showed them and shows its failure apart from the selection", async () => {
  i18n.set("en");
  const receipt = {
    results: [
      { id: "org_change:oc-1", status: "DECIDED" as const },
      { id: "org_change:oc-2", status: "REFUSED" as const, error_code: "approval_head_unresolved" },
      { id: "org_change:oc-3", status: "REFUSED" as const, error_code: "approval_head_unresolved" },
      { id: "org_change:oc-4", status: "DECIDED" as const, effective_date: "2026-12-24", preflight: { computedAt: "2026-12-24T03:00:00Z", stale: false, headcount: 3, dependentsTotal: 0, warnings: [], blockers: [{ code: "workplace_not_open", label: "raw", dependentKind: "employee", count: 1 }] } },
      { id: "org_change:oc-5", status: "DECIDED" as const, effective_date: "2026-12-24", preflight: { computedAt: "2026-12-24T03:00:00Z", stale: false, headcount: 3, dependentsTotal: 0, warnings: [{ code: "CHECKED_IN_PART", label: "raw", acknowledge: false }], blockers: [] } },
    ],
    names: { "org_change:oc-1": "OC-1", "org_change:oc-2": "OC-2026-09", "org_change:oc-4": "OC-4", "org_change:oc-5": "OC-5" },
  };
  const html = await renderInRouter(<BulkOutcome changed={[]} error={null} receipt={receipt} />);
  expect(html).toContain(t("approvals.bulk.receipt", { decided: 3, refused: 2 }));
  expect(html).toContain(t("approvals.bulk.refusedItem", { name: "OC-2026-09", reason: t("approvals.viewer.headUnresolved") }));
  expect(html).toContain(t("approvals.bulk.refusedItem", { name: t("approvals.document.title"), reason: t("approvals.viewer.headUnresolved") }));
  // Approved, and something stands in the way of its day.
  expect(html).toContain(t("approvals.bulk.refusedItem", { name: "OC-4", reason: `${t("orgChange.decided.applies", { date: fmtDate("2026-12-24") })}\n${t("orgChange.refused.code.workplace_not_open")}` }));
  // Approved, and the check ran only in part.
  expect(html).toContain(t("approvals.bulk.refusedItem", { name: "OC-5", reason: `${t("orgChange.decided.applies", { date: fmtDate("2026-12-24") })}\n${t("orgChange.preflight.code.CHECKED_IN_PART")}` }));
  expect(html).not.toContain("OC-1:");
  expect(html).not.toContain("org_change:oc-");

  const failed = await renderInRouter(<BulkOutcome changed={[]} error={new ApiError(403, "forbidden", "")} receipt={null} />);
  expect(failed).toContain('role="alert"');
  expect(failed).not.toContain(t("approvals.bulk.receipt", { decided: 0, refused: 0 }));
});
