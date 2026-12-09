// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import type { ApprovalDocument, ApprovalItem } from "../api";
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
  const root = createRootRoute();
  const page = createRoute({ getParentRoute: () => root, path: "/approvals", component: () => element });
  const detail = createRoute({ getParentRoute: () => root, path: "/approvals/$approvalId", component: () => null });
  const payrollRun = createRoute({ getParentRoute: () => root, path: "/payroll/runs/$id", component: () => null });
  const router = createRouter({
    routeTree: root.addChildren([page, detail, payrollRun]),
    history: createMemoryHistory({ initialEntries: ["/approvals"] }),
  });
  await router.load();
  return renderToStaticMarkup(<RouterProvider router={router} />);
}

const eligibleItem: ApprovalItem = {
  id: "payroll_run:run-1",
  box: "pending",
  document_no: "PAY-2026-12",
  title: "December Payroll",
  summary: "Monthly run",
  source: { key: "payroll", label: "Payroll" },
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
  viewer: { kind: "payroll_run", id: "run-1" },
};

const stepUpItem: ApprovalItem = {
  ...eligibleItem,
  id: "org_change:oc-2",
  document_no: "OC-2026-09",
  title: "Org Restructure",
  source: { key: "org_change", label: "Org change" },
  due_at: "2026-12-12T09:00:00Z",
  delegated_from: null,
  step_up_required: true,
};

test("ConsoleApprovalsTable renders due dates, delegate badge, inline actions, and bulk action bar", async () => {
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
      onQuickApprove={() => {}}
      onQuickReview={() => {}}
    />,
  );

  expect(html).toContain('data-selectable="true"');
  expect(html).toContain(t("approvals.col.dueAt"));
  expect(html).toContain(t("approvals.delegate.badge"));
  expect(html).toContain(t("approvals.delegate.for", { name: "Choi Director" }));
  expect(html).toContain("Lee Delegate");
  // Bulk action bar appears when rows are checked.
  expect(html).toContain(t("approvals.bulk.approve"));
  expect(html).toContain(t("approvals.bulk.clear"));
  // Inline approve renders once (eligibleItem only; stepUpItem suppresses quick approve).
  const approveMatches = html.match(new RegExp(`>${t("approvals.inline.approve")}<`, "g"));
  expect(approveMatches).toHaveLength(1);
  // Both pending items offer inline return and reject review triggers.
  const returnMatches = html.match(new RegExp(`>${t("approvals.inline.return")}<`, "g"));
  const rejectMatches = html.match(new RegExp(`>${t("approvals.inline.reject")}<`, "g"));
  expect(returnMatches).toHaveLength(2);
  expect(rejectMatches).toHaveLength(2);
});

test("ConsoleApprovalSideView renders delegate chip, acted_as_delegate_for step, and payroll viewer link", async () => {
  i18n.set("en");
  const doc: ApprovalDocument = {
    ...eligibleItem,
    facts: [
      { key: "pay_period", label: "Pay period", value: "2026-12-01 ~ 2026-12-31" },
      { key: "net_total", label: "Net pay", value: "350,000,000" },
    ],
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
    body: [{ key: "gross_total", label: "Gross pay", value: "400,000,000" }],
    revision: 1,
    fingerprint: "fp-1",
    consequence: "final",
    opinion_max: 500,
    my_actions: { kind: "none" },
  };

  const html = await renderInRouter(<ConsoleApprovalSideView document={doc} />);
  expect(html).toContain(t("approvals.delegate.for", { name: "Choi Director" }));
  expect(html).toContain(t("approvals.delegate.for", { name: "Han Manager" }));
  expect(html).toContain("350,000,000");
  expect(html).toContain("/payroll/runs/run-1");
  // Print-only stamp box must NEVER render on screen.
  expect(html).not.toContain(t("approvals.print.stampBox"));
});
