// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { readIdentity } from "../lib/query";
import { commitLabel } from "../ui/composer/actions";
import type { AttentionInboxItem } from "../features/home/domain/inbox-filter";
import { WorklistLower } from "../features/home/ui/worklist-lower";
import { hasDistinctTaskLead, inlineDecisionClass, worklistItemHref } from "../features/home/domain/inline-decide";
import { consoleInlineRowAction, consoleRecordBody, consoleRecordFooter, inboxAction } from "./inbox-action";

vi.mock("@tanstack/react-query", async original => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: (options: Parameters<typeof readIdentity>[0]) => {
    const path = String(JSON.parse(readIdentity(options))[0]);
    if (path === "/api/v1/org-units") {
      return {
        data: { items: [{ id: "u-2", name: "Unit Two", headcount: 18 }, { id: "u-3", name: "Unit Three", headcount: 12 }] },
        isPending: false,
        isFetching: false,
        isError: false,
        isSuccess: true,
      };
    }
    if (path === "/api/v1/org-changes/{id}") {
      return {
        data: {
          id: "change-action-test",
          code: "OC-2026-0999",
          kind: "REORG",
          status: "IN_APPROVAL",
          target: { kind: "ORG_UNIT", ref: "u-2", label: "Merge units" },
          effectiveDate: "2026-12-01",
          reason: "Consolidation",
          headcount: 12,
          siteCount: 1,
          teamCount: 2,
          draftedBy: "user-1",
          draftedByName: "Lee",
          createdAt: "2026-11-01T00:00:00Z",
          updatedAt: "2026-11-01T00:00:00Z",
          proposal: [
            { op: "REASSIGN_ORG_UNIT", fromOrgUnit: "u-3", toOrgUnit: "u-2", scope: { company: "c-1" } },
            { op: "DISSOLVE_ORG_UNIT", orgUnitId: "u-3", mergedInto: "u-2" },
          ],
          approvalSteps: [{ id: "s-1", stepOrder: 1, roleKey: "executive", decision: "PENDING", decidedByName: null }],
          settlementItems: [],
          events: [],
        },
        isPending: false,
        isFetching: false,
        isError: false,
        isFetchedAfterMount: true,
        isSuccess: true,
      };
    }
    if (path === "/api/v1/approvals/{id}") {
      return {
        data: {
          id: "run-action-test",
          box: "pending",
          title: "Leave approval",
          summary: "Lee · 12-01 ~ 2027-11-30",
          document_no: "AP-2026-0192",
          decision_refusal: null,
          source: { key: "leave", label: "Leave" },
          status: { key: "IN_APPROVAL" },
          requester: { id: "u-1", name: "Lee" },
          requested_at: "2026-11-09T09:00:00+09:00",
          facts: [],
          route: [{ id: "st-1", role_key: "hr", assignee: "Moon", state: "current" }],
          viewer: { kind: "org_change", id: "run-action-test" },
          body: [],
          revision: 1,
          fingerprint: "fp-1",
          consequence: "final",
          opinion_max: 500,
          my_actions: { kind: "approve", reject: { consequence: "request_ends", reason_domain: "org_change_reject" } },
        },
        isPending: false,
        isFetching: false,
        isError: false,
        isFetchedAfterMount: true,
        isSuccess: true,
      };
    }
    return { data: undefined, isPending: false, isFetching: false, isError: false, isSuccess: true, isFetchedAfterMount: true };
  },
}));

beforeAll(() => loadCatalog("ko"));

test("inboxAction, consoleInlineRowAction, and consoleRecordBody enforce can_decide and emit distinct diffs", () => {
  const item: AttentionInboxItem = {
    id: "action-test-item",
    kind: "org_change_approve",
    lane: "turn",
    title: "Merge units",
    ref: "OC-2026-0999",
    urg: "wait",
    due: "2026-12-01T00:00:00+09:00",
    dueTone: "neutral",
    done: false,
    days_remaining: 21,
    can_decide: false,
    links: [{ kind: "org_change", id: "change-action-test" }],
    context: { command: "approve", drafter: "Lee", reason: "Pending decision" },
  };
  expect(consoleInlineRowAction(item, "home-title", vi.fn())).toBeNull();
  expect(inboxAction(item, "home-title")).toBeNull();

  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const renderWithQc = (node: React.ReactNode) =>
    renderToStaticMarkup(<QueryClientProvider client={client}>{node}</QueryClientProvider>);

  const decidableMarkup = renderWithQc(inboxAction({ ...item, can_decide: true }, "home-title"));
  expect(decidableMarkup).toContain(commitLabel({ kind: "orgChange", mode: "approve" }));

  const bodyMarkup = renderWithQc(consoleRecordBody(item));
  expect(bodyMarkup).toContain("Unit Two");
  expect(bodyMarkup).toContain(t("home.worklist.personCount", { count: 18 }));
  expect(bodyMarkup).toContain(t("home.worklist.personCount", { count: 30 }));
  expect(bodyMarkup).toContain("Unit Three");
  expect(bodyMarkup).toContain(t("home.worklist.personCount", { count: 12 }));
  expect(bodyMarkup).toContain(t("orgPropose.diff.chip.dissolved"));

  const leaveItem: AttentionInboxItem = {
    id: "leave-app-1",
    kind: "approval",
    lane: "turn",
    title: "Leave approval",
    ref: "",
    urg: "wait",
    due: "2026-11-15T09:00:00+09:00",
    dueTone: "warn",
    done: false,
    days_remaining: 5,
    can_decide: true,
    links: [{ kind: "approval_run", id: "run-action-test" }],
  };
  const leaveInline = renderWithQc(consoleInlineRowAction(leaveItem, "home-title", vi.fn()));
  expect(leaveInline).toContain(t("uiWorklist.reject"));
  expect(leaveInline).toContain(t("uiWorklist.approve"));
  expect(consoleInlineRowAction({ ...leaveItem, can_decide: false }, "home-title", vi.fn())).toBeNull();

  const leaveBody = renderWithQc(consoleRecordBody(leaveItem));
  expect(leaveBody).toContain("AP-2026-0192");
  expect(leaveBody).toContain("Lee");
  const leaveFooterDenied = renderWithQc(consoleRecordFooter({ ...leaveItem, can_decide: false }, "home-title", vi.fn()));
  expect(leaveFooterDenied).toContain(t("approvals.viewer.unavailable"));

  const router = createRouter({
    routeTree: createRootRoute(),
    history: createMemoryHistory({ initialEntries: ["/"] }),
  });
  const unlockItem: AttentionInboxItem = {
    id: "unlock-exc-route",
    kind: "period_unlock",
    lane: "turn",
    title: "Sole unlock",
    ref: "",
    urg: "today",
    dueTone: "warn",
    done: false,
    days_remaining: 0,
    links: [{ kind: "period_lock", id: "00000000-0000-4000-8000-000000000901" }],
    context: {
      unlock: {
        domain: "attendance",
        periodStart: "2026-10-01",
        periodEnd: "2026-10-31",
        requester: "Lee",
        reason_code: "RETRO_CORRECTION",
        exceptionId: "00000000-0000-4000-8000-000000000902",
      },
    },
  };
  const lowerUnlockHtml = renderWithQc(
    <RouterContextProvider router={router}>
      <WorklistLower items={[unlockItem]} action={inboxAction} canOrgStructure={false} />
    </RouterContextProvider>,
  );
  expect(lowerUnlockHtml).toContain(t("periodLocks.review.acknowledge"));
  expect(lowerUnlockHtml).toContain(t("periodLocks.request.chip.PENDING"));
});

test("a payroll run approved alone shows the review action on its row and links to the run", () => {
  const review: AttentionInboxItem = {
    id: "sole_holder_review:00000000-0000-4000-8000-000000000903",
    kind: "payroll_sole_holder_review",
    lane: "turn",
    title: "December payroll",
    ref: "",
    urg: "today",
    dueTone: "warn",
    done: false,
    days_remaining: 30,
    links: [{ kind: "pay_run", id: "00000000-0000-4000-8000-000000000904" }],
  };
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{inboxAction(review)}</QueryClientProvider>);
  expect(html).toContain(t("periodLocks.review.acknowledge"));
  expect(inlineDecisionClass(review)).toBe("sole_holder_review");
  expect(worklistItemHref(review)).toBe("/payroll/runs/00000000-0000-4000-8000-000000000904");
});

test("a salary account confirmed alone shows the review action on its row and links to the person", () => {
  const review: AttentionInboxItem = {
    id: "sole_holder_review:00000000-0000-4000-8000-000000000905",
    kind: "bank_account_sole_holder_review",
    lane: "turn",
    title: "Kim Synthetic",
    ref: "",
    urg: "today",
    dueTone: "warn",
    done: false,
    days_remaining: 30,
    links: [{ kind: "employee", id: "00000000-0000-4000-8000-000000000906" }, { kind: "bank_account_confirm", id: "00000000-0000-4000-8000-000000000905" }],
  };
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{inboxAction(review)}</QueryClientProvider>);
  expect(html).toContain(t("periodLocks.review.acknowledge"));
  expect(inlineDecisionClass(review)).toBe("sole_holder_review");
  expect(worklistItemHref(review)).toBe("/people/00000000-0000-4000-8000-000000000906");
  // Without its confirmation link the row offers nothing to record.
  expect(inboxAction({ ...review, links: review.links!.slice(0, 1) })).toBeNull();
});

test("leave approved alone shows the review action on its row and links to the leave", () => {
  const review: AttentionInboxItem = {
    id: "sole_holder_review:00000000-0000-4000-8000-000000000907",
    kind: "leave_sole_holder_review",
    lane: "turn",
    title: "Kim Synthetic",
    ref: "",
    urg: "today",
    dueTone: "warn",
    done: false,
    days_remaining: 30,
    links: [{ kind: "approval_run", id: "leave:00000000-0000-4000-8000-000000000908" }, { kind: "leave_sole_holder", id: "00000000-0000-4000-8000-000000000907" }],
  };
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{inboxAction(review)}</QueryClientProvider>);
  expect(html).toContain(t("periodLocks.review.acknowledge"));
  expect(inlineDecisionClass(review)).toBe("sole_holder_review");
  expect(worklistItemHref(review)).toBe("/approvals/leave%3A00000000-0000-4000-8000-000000000908");
});

test("access on a closing department is decided on its row, which links nowhere its reader may not look", () => {
  const link = { kind: "access_move" as const, id: "00000000-0000-4000-8000-000000000907" };
  const task: AttentionInboxItem = { id: `access_move:${link.id}`, kind: "access_move", lane: "turn", title: "Packing", ref: "OC-1", urg: "today", dueTone: "warn", done: false, days_remaining: 0, links: [link] };
  expect(inlineDecisionClass(task)).toBe("access_move");
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{inboxAction(task)}</QueryClientProvider>);
  expect(html).toContain(commitLabel({ kind: "orgAccess", mode: "assign" }));
  expect(worklistItemHref(task)).toBeNull();
  // The title is the department: the row still has to name the task.
  expect(hasDistinctTaskLead(task)).toBe(false);
});
