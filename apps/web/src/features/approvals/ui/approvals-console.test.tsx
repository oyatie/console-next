// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import type { ApprovalDocument, ApprovalItem } from "../api";
import { ApprovalDecisionPanel } from "./approval-decision-panel";
import { ConsoleApprovalSideView, ConsoleApprovalsTable } from "./approvals-console";

beforeAll(async () => {
  await loadCatalog("ko");
  await loadCatalog("en");
});

afterEach(() => {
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
  expect(html).not.toContain(">Approve<");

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

  const html = await renderInRouter(<ConsoleApprovalSideView document={doc} />);
  expect(html).toContain(t("approvals.delegate.for", { name: "Choi Director" }));
  expect(html).toContain(t("approvals.delegate.for", { name: "Han Manager" }));
  expect(html).toContain("/org/changes/oc-1");
  // Print-only stamp box must NEVER render on screen.
  expect(html).not.toContain(t("approvals.print.stampBox"));
});

test("ApprovalDecisionPanel hides return action when approvals-return-bulk-print toggle is off", async () => {
  i18n.set("en");
  const doc: ApprovalDocument = {
    ...eligibleItem,
    body: [],
    revision: 1,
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
});
