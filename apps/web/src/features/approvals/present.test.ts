// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterEach, expect, test } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { approvalQueueContextFromPages, approvalRouteSteps, bulkEligible, bulkSelectAll, bulkToggle, decisionRefusalText, dueDaysRemaining, MAX_BULK_APPROVALS, proposalDiffs, relatedApprovalLinks } from "./present";
import type { ApprovalDocument, ApprovalItem, ApprovalPage } from "./api";

afterEach(() => i18n.set("ko"));

test.each(["ko", "en"] as const)("read and command refusals share the unavailable message in %s", async locale => {
  await loadCatalog(locale);
  i18n.set(locale);
  expect(decisionRefusalText("approval_decision_unavailable")).toBe(t("approvals.viewer.unavailable"));
  expect(decisionRefusalText("future_refusal")).toBe(t("approvals.viewer.blockedHint"));
});

test("proposalDiffs formats org unit rename, move, reassign, dissolve, create without duplicating subject and before", async () => {
  await loadCatalog("ko");
  i18n.set("ko");
  const diffs = proposalDiffs({
    title: "Org restructure",
    proposal_names: { u1: "Team A", u2: "Team B", p1: "Division 1" },
    proposal: [
      { op: "RENAME_ORG_UNIT", orgUnitId: "u1", name: "Team A2" },
      { op: "MOVE_ORG_UNIT", orgUnitId: "u1", parentId: "p1" },
      { op: "REASSIGN_ORG_UNIT", fromOrgUnit: "u1", toOrgUnit: "u2", scope: { company: "c1" } },
      { op: "DISSOLVE_ORG_UNIT", orgUnitId: "u1", mergedInto: "u2" },
      { op: "CREATE_ORG_UNIT", kind: "TEAM", name: "Team C", parentId: "p1" },
    ],
  });
  expect(diffs).toEqual([
    { id: "op-0", subject: t("orgPropose.diff.chip.renamed"), before: "Team A", after: "Team A2" },
    { id: "op-1", subject: "Team A", before: t("orgPropose.diff.now"), after: "Division 1" },
    { id: "op-2", subject: t("home.worklist.impact.transfer"), before: "Team A", after: "Team B" },
    { id: "op-3", subject: "Team A", before: t("enum.unitStatus.ACTIVE"), after: t("orgPropose.diff.chip.dissolved") },
    { id: "op-4", subject: "Team C", after: `${t("orgPropose.diff.chip.created")} · Division 1` },
  ]);
  for (const row of diffs) {
    expect(row.subject).not.toBe(row.before);
  }
});

test("approvalRouteSteps provides fallback step status meta and hides current-step turn meta when decision_refusal is set", async () => {
  await loadCatalog("ko");
  i18n.set("ko");
  const base: ApprovalDocument = {
    id: "d1",
    box: "pending",
    title: "Doc",
    summary: "Summary",
    source: { key: "org_change", label: "Org" },
    status: { key: "IN_APPROVAL", label: "In approval", tone: "warn" },
    requested_at: "2026-11-06T09:00:00Z",
    facts: [],
    route: [
      { id: "s1", label: "Draft", assignee: "Kim", state: "done", meta: "11-06" },
      { id: "s2", label: "Approve", assignee: "Moon", state: "current", meta: "Your turn" },
    ],
    body: [],
    revision: 1,
    fingerprint: "fp-1",
    consequence: "final",
    opinion_max: 500,
    my_actions: { kind: "none" },
  };
  expect(approvalRouteSteps(base)[1]?.meta).toBe("Your turn");
  expect(approvalRouteSteps({ ...base, decision_refusal: "org_change_sod_violation" })[1]?.meta).toBeUndefined();
  const inferred = approvalRouteSteps({
    ...base,
    route: [
      { id: "s1", label: "Draft", assignee: "Kim", state: "done" },
      { id: "s2", label: "Approve", assignee: "Moon", state: "current" },
      { id: "s3", label: "Final", assignee: "Han", state: "waiting" },
    ],
  });
  expect(inferred.map(step => step.meta)).toEqual([
    `${t("home.inbox.tab.done")} 11-06`,
    t("orgChange.chain.current"),
    t("orgChange.settle.waiting"),
  ]);
  const step = { id: "s1", label: "Leave approver", state: "waiting" as const, decided_at: "2026-11-07T09:00:00Z" };
  expect(approvalRouteSteps({ ...base, status: { ...base.status, key: "CANCELLED" }, route: [step] })[0]?.meta).toBe(t("requestOutcome.CANCELLED"));
});

test("relatedApprovalLinks derives genuine roster, org, and viewer links", async () => {
  await loadCatalog("ko");
  i18n.set("ko");
  const links = relatedApprovalLinks({
    source: { key: "org_change", label: "Org change" },
    viewer: { kind: "org_change", id: "oc-1" },
    proposal: [
      { op: "REASSIGN_ORG_UNIT", fromOrgUnit: "u3", toOrgUnit: "u2", scope: { company: "c1" } },
      { op: "DISSOLVE_ORG_UNIT", orgUnitId: "u3", mergedInto: "u2" },
    ],
    proposal_names: { u2: "Team 2", u3: "Team 3" },
  });
  expect(links.map(link => ({ kind: link.kind, label: link.label, to: link.to }))).toEqual([
    { kind: t("approvals.related.roster"), label: "Team 3", to: "/people" },
    { kind: t("approvals.related.org"), label: "Team 2", to: "/org" },
    { kind: t("approvals.related.org"), label: `Team 3 (${t("orgPropose.diff.chip.dissolved")})`, to: "/org" },
    { kind: "Org change", label: t("approvals.openSource"), to: "/org/changes/$id" },
  ]);
});

test("approvalQueueContextFromPages derives exact total and neighbors without inflating complete filtered lists", () => {
  const item = (id: string, box: ApprovalItem["box"] = "pending"): ApprovalItem => ({
    id,
    box,
    title: id,
    summary: id,
    source: { key: "org_change", label: "Org change" },
    status: { key: "IN_APPROVAL", label: "In approval", tone: "warn" },
    requested_at: "2026-11-06T09:00:00Z",
    facts: [],
    route: [],
  });
  const counts = { pending: 6, upcoming: 2, requested: 3, reference: 2, completed: 8 };
  const makePage = (items: ApprovalItem[], next_cursor: string | null = null): ApprovalPage => ({
    items,
    counts,
    sources: [],
    next_cursor,
  });

  expect(approvalQueueContextFromPages([], "d1")).toBeNull();
  expect(approvalQueueContextFromPages([makePage([item("d1")])], "missing")).toBeNull();

  // Complete 1-item filtered result must report total=1, not counts.pending=6.
  expect(approvalQueueContextFromPages([makePage([item("AP-2026-0419")], null)], "AP-2026-0419")).toEqual({
    index: 1,
    total: 1,
    prevId: undefined,
    nextId: undefined,
  });

  // Complete 6-item unfiltered list reports exact neighbors and total=6.
  const sixItems = ["d1", "d2", "d3", "d4", "d5", "d6"].map(id => item(id));
  expect(approvalQueueContextFromPages([makePage(sixItems, null)], "d1")).toEqual({
    index: 1,
    total: 6,
    prevId: undefined,
    nextId: "d2",
  });
  expect(approvalQueueContextFromPages([makePage(sixItems, null)], "d2")).toEqual({
    index: 2,
    total: 6,
    prevId: "d1",
    nextId: "d3",
  });

  // Partial paginated list with next_cursor uses max(items.length, counts[box]).
  expect(approvalQueueContextFromPages([makePage([item("d1"), item("d2")], "cursor-2")], "d2")).toEqual({
    index: 2,
    total: 6,
    prevId: "d1",
    nextId: undefined,
  });

  // Multi-page complete list (last page has next_cursor=null) uses items.length.
  expect(
    approvalQueueContextFromPages(
      [makePage([item("d1"), item("d2")], "cursor-2"), makePage([item("d3")], null)],
      "d3",
    ),
  ).toEqual({
    index: 3,
    total: 3,
    prevId: "d2",
    nextId: undefined,
  });
});

test("dueDaysRemaining computes KST whole-day deltas for overdue, today, future, and invalid values", () => {
  const now = new Date("2026-12-09T03:00:00Z"); // 2026-12-09 12:00 KST
  expect(dueDaysRemaining(null, now)).toBeNull();
  expect(dueDaysRemaining(undefined, now)).toBeNull();
  expect(dueDaysRemaining("not-a-date", now)).toBeNull();
  expect(dueDaysRemaining("2026-12-07T09:00:00Z", now)).toBe(-2);
  expect(dueDaysRemaining("2026-12-09T14:59:00Z", now)).toBe(0);
  expect(dueDaysRemaining("2026-12-12T00:00:00Z", now)).toBe(3);
});

test("decisionRefusalText, approvalRouteSteps, and relatedApprovalLinks cover bulk refusals, delegation, and return", async () => {
  await loadCatalog("en");
  i18n.set("en");
  expect(decisionRefusalText("step_up_required")).toBe(t("approvals.bulk.stepUpRequired"));
  expect(decisionRefusalText("bulk_decision_disabled")).toBe(t("approvals.bulk.disabled"));
  expect(decisionRefusalText("period_busy")).toBe(t("approvals.bulk.busy"));
  expect(decisionRefusalText("payroll_busy")).toBe(t("approvals.bulk.busy"));
  expect(decisionRefusalText("approval_delegation_sod_violation")).toBe(t("approvals.viewer.delegationSod"));

  const doc: ApprovalDocument = {
    id: "org_change:oc-99",
    box: "completed",
    title: "Org Reorg",
    summary: "Summary",
    source: { key: "org_change", label: "Organization change" },
    status: { key: "RETURNED", label: "Returned", tone: "warn" },
    requested_at: "2026-12-01T09:00:00Z",
    facts: [],
    route: [
      {
        id: "s1",
        label: "Executive",
        assignee: "Lee",
        state: "failed",
        decision: "RETURNED",
        acted_as_delegate_for: { id: "u-ceo", name: "Choi" },
      },
    ],
    body: [],
    revision: 1,
    fingerprint: "fp-99",
    consequence: "final",
    opinion_max: 500,
    my_actions: { kind: "none" },
    viewer: { kind: "org_change", id: "oc-99" },
  };
  const steps = approvalRouteSteps(doc, true);
  expect(steps[0]?.who).toContain(t("approvals.delegate.for", { name: "Choi" }));
  // Delegate marks ship with the returns release: until then the route names the decider alone.
  expect(approvalRouteSteps(doc, false)[0]?.who).toBe("Executive · Lee");
  expect(steps[0]?.meta).toBe(t("approvals.status.returned"));

  const links = relatedApprovalLinks(doc);
  expect(links).toEqual([
    {
      key: "viewer-oc-99",
      kind: "Organization change",
      label: t("approvals.openSource"),
      to: "/org/changes/$id",
      params: { id: "oc-99" },
    },
  ]);

  const payrollLinks = relatedApprovalLinks({
    ...doc,
    source: { key: "payroll", label: "Payroll" },
    viewer: { kind: "payroll_run", id: "run-99" },
  });
  expect(payrollLinks).toEqual([
    {
      key: "viewer-run-99",
      kind: "Payroll",
      label: t("approvals.openSource"),
      to: "/payroll/runs/$id",
      params: { id: "run-99" },
    },
  ]);
});

const bulkRow = (n: number, patch: Partial<ApprovalItem> = {}): ApprovalItem => ({
  id: `org_change:bulk-${n}`, box: "pending", title: `Change ${n}`, summary: "", document_no: `OC-${n}`,
  source: { key: "org_change", label: "Organization change" }, status: { key: "IN_APPROVAL", label: "In approval", tone: "info" },
  requester: { id: "u-req", name: "Requester" }, requested_at: "2026-12-01T01:00:00Z", revision: 1, facts: [], route: [], ...patch,
});

test("bulk select all stops at the server's batch limit and skips rows it cannot send as listed", () => {
  const rows = [
    bulkRow(0, { revision: undefined }),
    bulkRow(1, { step_up_required: true }),
    bulkRow(2, { decision_refusal: "approval_head_unresolved" }),
    ...Array.from({ length: MAX_BULK_APPROVALS + 5 }, (_, i) => bulkRow(i + 3)),
  ];
  expect(MAX_BULK_APPROVALS).toBe(50);
  expect(rows.slice(0, 3).some(bulkEligible)).toBe(false);
  const all = Object.keys(bulkSelectAll(rows));
  expect(all).toHaveLength(MAX_BULK_APPROVALS);
  expect(all[0]).toBe("org_change:bulk-3");
  expect(all).not.toContain("org_change:bulk-0");
});

test("a payroll run is not approved in bulk: its row does not show the amounts", () => {
  const run = bulkRow(1, { id: "payroll_run:run-1", source: { key: "payroll", label: "Payroll" }, viewer: { kind: "payroll_run", id: "run-1" } });
  expect(bulkEligible(run)).toBe(false);
  expect(Object.keys(bulkSelectAll([run, bulkRow(2)]))).toEqual(["org_change:bulk-2"]);
});

test("a row past the batch limit stays unchecked and unchecking frees a place", () => {
  const full = Object.fromEntries(Array.from({ length: MAX_BULK_APPROVALS }, (_, i) => [`id-${i}`, 1]));
  const extra = { id: "id-extra", revision: 2 };
  expect(bulkToggle(full, extra, true)).toEqual(full);
  const freed = bulkToggle(full, { id: "id-0", revision: 1 }, false);
  expect(Object.keys(freed)).toHaveLength(MAX_BULK_APPROVALS - 1);
  expect(bulkToggle(freed, extra, true)).toEqual({ ...freed, "id-extra": 2 });
});

test("ticking a row again takes the revision it shows now", () => {
  expect(bulkToggle({ "id-1": 1, "id-2": 1 }, { id: "id-1", revision: 2 }, true)).toEqual({ "id-1": 2, "id-2": 1 });
});
