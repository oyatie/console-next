// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { afterAll, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { myAccessQuery } from "../../../reference/authz/api";
import type { ApprovalDocument, ApprovalItem } from "../api";
import { bulkReleased, bulkSelectAll, decisionRefusalText } from "../present";
import { ApprovalDecisionPanel } from "./approval-decision-panel";
import { ConsoleApprovalSideView, ConsoleApprovalsTable } from "./approvals-console";

// Leave ships on its own release: the one for returns, bulk and print stays off in every test here.
vi.mock("../../../lib/release-toggles", async (original) => ({
  ...(await original<typeof import("../../../lib/release-toggles")>()),
  useReleaseToggle: () => false,
}));

beforeAll(() => loadCatalog("ko"));
// The day the list is read, against which a leave has begun or not.
beforeAll(() => { vi.useFakeTimers({ toFake: ["Date"], now: new Date("2026-12-20T00:30:00+09:00") }); });
afterAll(() => { vi.useRealTimers(); });

async function html(element: React.JSX.Element, client = new QueryClient()) {
  const root = createRootRoute();
  const page = createRoute({ getParentRoute: () => root, path: "/approvals", component: () => element });
  const detail = createRoute({ getParentRoute: () => root, path: "/approvals/$approvalId", component: () => null });
  const router = createRouter({ routeTree: root.addChildren([page, detail]), history: createMemoryHistory({ initialEntries: ["/approvals"] }) });
  await router.load();
  return renderToStaticMarkup(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
}

const leave = (id: string, more: Partial<NonNullable<ApprovalItem["leave"]>> = {}, item: Partial<ApprovalItem> = {}): ApprovalItem => ({
  id: `leave:${id}`,
  box: "pending",
  document_no: `LV-2026-12-${id}`,
  title: `Applicant ${id}`,
  summary: "",
  source: { key: "leave", label: "Leave" },
  status: { key: "IN_APPROVAL", label: "In approval", tone: "info" },
  requester: { id: `u-${id}`, name: `Applicant ${id}` },
  requested_at: "2026-12-07T01:00:00Z",
  revision: 1,
  facts: [],
  route: [],
  viewer: null,
  leave: {
    leave_type: "annual", partial_day_period: null, start_date: "2026-12-24", end_date: "2026-12-24",
    workplace: "Plant", unit: "Line 1", charge_units: "1.000000", remaining_units: "16.500000", remaining_after_units: "15.500000",
    unit_headcount: 33, others_away: 5, ...more,
  },
  ...item,
});

const other: ApprovalItem = { ...leave("org"), id: "org_change:1", title: "Team split", leave: undefined };

const document = (more: Partial<ApprovalDocument> = {}): ApprovalDocument => ({
  ...leave("A"),
  body: [],
  fingerprint: "f1",
  consequence: "final",
  opinion_max: 500,
  revision: 1,
  my_actions: { kind: "approve", step_up_required: false, time_change: { available: false, on_duty: 27 } },
  leave: {
    ...leave("A").leave!,
    days: [
      { date: "2026-12-24", scheduled_minutes: 480, charge_units: "1.000000", others_away: 5 },
      { date: "2026-12-25", day_off: "public_holiday", charge_units: "0.000000", others_away: 1 },
    ],
    others: [{ name: "Teammate", leave_type: "half_day", partial_day_period: "pm", start_date: "2026-12-24", end_date: "2026-12-24", status: "approved" }],
  },
  ...more,
});

test("bulk approval takes a leave request only with a known charge and no refusal, and other sources only on their own release", () => {
  const rows = [leave("A"), leave("B", { charge_units: null }), leave("C", {}, { decision_refusal: "leave_balance_insufficient" }), other];
  expect(Object.keys(bulkSelectAll(bulkReleased(rows, false)))).toEqual(["leave:A"]);
  expect(Object.keys(bulkSelectAll(bulkReleased(rows, true)))).toEqual(["leave:A", "org_change:1"]);
});

test("each reason a leave request is left has its own words", () => {
  const codes = ["leave_balance_insufficient", "leave_balance_unknown", "leave_calendar_review_required", "leave_decide_requester_forbidden", "leave_decide_resolver_forbidden", "leave_period_closed", "leave_no_scheduled_workdays", "leave.refuse.identity_unbound", "approval_document_changed"];
  const texts = codes.map(decisionRefusalText);
  expect(new Set(texts).size).toBe(codes.length);
  expect(texts).not.toContain(t("approvals.viewer.blockedHint"));
  expect(texts).toContain(t("approvals.leave.noWorkday"));
});

test("a list of leave alone shows whose, which days, what they take and who else is away", async () => {
  const table = (items: ApprovalItem[]) => html(
    <ConsoleApprovalsTable items={items} onSelect={() => {}} emptyTitle="" selectable checkable={bulkReleased(items, false)} checkedIds={[]} onToggleCheck={() => {}} onToggleAll={() => {}} />,
  );
  const short = leave("B", { remaining_after_units: "-1.000000" }, { decision_refusal: "leave_balance_insufficient" });
  const markup = await table([leave("A"), short]);
  for (const text of ["Applicant A", "LV-2026-12-A", "Plant › Line 1", t("leave.type.annual"), t("leave.balance.days", { days: "15.5" }), t("approvals.leave.ofPeople", { count: 5, total: 33 })])
    expect(markup).toContain(text);
  expect(markup).toContain(t("approvals.select.row", { title: "Applicant A" }));
  expect(markup).not.toContain(t("approvals.select.row", { title: "Applicant B" }));
  expect(markup).toContain('data-cell-tone="danger"');
  // Beside other kinds a request is one more row of the common list, and only it can be chosen.
  const mixed = await table([leave("A"), other]);
  expect(mixed).toContain(t("approvals.preview.route"));
  expect(mixed).toContain(t("approvals.select.row", { title: "Applicant A" }));
  expect(mixed).not.toContain(t("approvals.select.row", { title: "Team split" }));
});

test("a waiting request whose first day has passed is marked, a decided one is not", async () => {
  const table = (...items: ApprovalItem[]) => html(<ConsoleApprovalsTable items={items} onSelect={() => {}} emptyTitle="" />);
  const begun = { start_date: "2026-12-19", end_date: "2026-12-21" }, mark = t("approvals.leave.begun");
  expect(await table(leave("A", begun))).toContain(mark);
  expect(await table(leave("A", { ...begun, start_date: "2026-12-20" }))).not.toContain(mark);
  expect(await table(leave("A", begun, { status: { key: "APPROVED", label: "Approved", tone: "ok" } }))).not.toContain(mark);
});

test("leave is approved, with no refusal, no opinion and no figure the document already gives", async () => {
  const markup = await html(<ApprovalDecisionPanel document={document()} docked />);
  const buttons = [...markup.matchAll(/<button[^>]*>(.*?)<\/button>/g)].map(found => found[1]!.replace(/<[^>]*>/g, ""));
  expect(buttons).toEqual([t("composer.verb.approve")]);
  expect(markup).not.toContain("<textarea");
  expect(markup).not.toContain(t("leave.balance.days", { days: "15.5" }));

  const short = await html(<ApprovalDecisionPanel document={document({ my_actions: { kind: "approve", step_up_required: false, time_change: { available: true, on_duty: 0 } } })} docked />);
  expect(short).toContain(t("approvals.leave.timeChange"));
  expect(short).toContain(t("approvals.leave.nobodyOnDuty"));

});

test("the open request shows each day's planned work and deduction, and who else is away", async () => {
  const markup = await html(<ConsoleApprovalSideView document={document()} />);
  for (const text of [t("approvals.leave.off.public_holiday"), t("approvals.leave.people", { count: 5 }), "Teammate", t("leave.type.halfPm"), t("leave.status.approved")])
    expect(markup).toContain(text);
});

test("a step nobody is named for shows its role once in the approval line", async () => {
  const role = t("leave.approval.branchHr");
  const step = { id: "s", label: role, assignee: "", state: "current" as const };
  const markup = await html(<ConsoleApprovalSideView document={document({ route: [step] })} />);
  expect(markup.split(role)).toHaveLength(2);
  expect(await html(<ConsoleApprovalSideView document={document({ route: [{ ...step, assignee: "Kim" }] })} />)).toContain(`1 ${role}`);
});

test("leave that cannot be approved says why, and is returned or rejected as the server offers", async () => {
  const panel = (decision_refusal: string, reject: boolean) => html(<ApprovalDecisionPanel docked document={document({
    decision_refusal,
    my_actions: { kind: "approve", step_up_required: false, time_change: { available: false, on_duty: 27 }, send_back: { reject } },
  })} />);
  const buttons = (markup: string) => [...markup.matchAll(/<button([^>]*)>(.*?)<\/button>/g)].map(found => [found[2]!.replace(/<[^>]*>/g, ""), found[1]!.includes("disabled")]);
  for (const [code, why, reject] of [
    ["leave_balance_insufficient", t("common.failed.code.leave_balance_insufficient"), true],
    ["leave_balance_unknown", t("common.failed.code.leave_balance_unknown"), false],
    ["leave_no_scheduled_workdays", t("approvals.leave.noWorkday"), true],
    ["leave_period_closed", t("approvals.leave.periodClosed"), false],
  ] as const) {
    const markup = await panel(code, reject);
    expect(buttons(markup)).toEqual([
      ...(reject ? [[t("uiApprovalCard.reject"), false]] : []), [t("uiApprovalCard.return"), false], [t("composer.verb.approve"), true],
    ]);
    expect(markup).toContain(why);
    expect(markup).not.toContain(code);
    expect(markup).not.toContain(t("approvals.consequence.final"));
  }
});

test("a balance nobody entered leads to the roster import, for whoever may use it", async () => {
  const refused = document({ decision_refusal: "leave_balance_unknown" });
  const panel = async (kind: "TENANT" | "WORKPLACE") => {
    const client = new QueryClient();
    await client.fetchQuery({ ...myAccessQuery, queryFn: async () => ({ is_ops: false, entries: [{ domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind } }] }) as never });
    return html(<ApprovalDecisionPanel docked document={refused} />, client);
  };
  expect(await panel("TENANT")).toContain('href="/people/import"');
  expect(await panel("WORKPLACE")).not.toContain('href="/people/import"');
});

test("a day whose other absences the reader may not see shows a dash, not nobody", async () => {
  const leaveOnly = document();
  const markup = await html(<ConsoleApprovalSideView document={{ ...leaveOnly, leave: { ...leaveOnly.leave!, days: [{ date: "2026-12-24", scheduled_minutes: 480, charge_units: "1.000000", others_away: null }] } }} />);
  expect(markup).not.toContain(t("approvals.leave.people", { count: 0 }));
  expect(markup).toContain("—");
});
