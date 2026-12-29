// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { OrgChangeDetail } from "@console/api/pending";
import type { NextStep } from "../present";
import { ChangeNextStep } from "./change-next-step";
import { CancelDialog } from "./cancel-dialog";

const session = vi.hoisted(() => ({ me: "u-maker" }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ mutate: vi.fn(), isPending: false }) }));
vi.mock("../api", async (original) => ({ ...(await original<typeof import("../api")>()), me: () => session.me }));
vi.mock("@tanstack/react-router", async (original) => ({ ...(await original<typeof import("@tanstack/react-router")>()), Link: (p: { to: string; children?: React.ReactNode }) => <span data-to={p.to}>{p.children}</span> }));
vi.mock("./use-org-routed", () => ({ useOrgRouted: () => true }));
vi.mock("./sole-holder-decision", () => ({ SoleHolderDecisionCard: () => <section data-card="sole-holder" /> }));
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: (p: { title: React.ReactNode; consequence?: React.ReactNode; children?: React.ReactNode; actions?: React.ReactNode }) => <>{p.title}{p.consequence}{p.children}{p.actions}</>,
}));
beforeAll(() => loadCatalog("en"));

const step: OrgChangeDetail["approvalSteps"][number] = { id: "s1", stepOrder: 1, roleKey: "hr", decision: "PENDING", decidedByName: null };
const d = {
  id: "c1", code: "OC-1", status: "IN_APPROVAL", effectiveDate: "2099-01-01", draftedBy: "u-maker",
  approvalSteps: [step], events: [], settlementItems: [], proposal: [],
} as unknown as OrgChangeDetail;
const card = (s: NextStep, change: OrgChangeDetail = d, more: Partial<Parameters<typeof ChangeNextStep>[0]> = {}) => renderToStaticMarkup(
  <QueryClientProvider client={new QueryClient()}><ChangeNextStep d={change} s={s} title="Sales team merge" n={{ unit: () => undefined, region: () => undefined, branch: () => undefined }} today="2026-12-11" hold={false} editor={null}
    refetch={async () => ({})} onNote={() => {}} onReopen={() => {}} onEdit={() => {}} onPreflight={() => {}} {...more} /></QueryClientProvider>,
);

test("a draft says who decides first, and asks to confirm only the warnings the check marks", () => {
  const draft = { ...d, status: "DRAFT", approvalSteps: [] } as unknown as OrgChangeDetail;
  const report = {
    computedAt: "2026-12-11T00:00:00Z", stale: false, blockers: [], headcount: 0, dependentsTotal: 0, receipt: "r1",
    warnings: [{ code: "FREEZE_WINDOW_REVIEW", label: "Overlaps a pay close" }, { code: "ACCESS_ENDS", label: "Access ends", count: 2, acknowledge: true }],
  };
  const html = card({ kind: "submit" }, draft, { report, first: { stepOrder: 1, roleKey: "org_unit_head", assignedUserName: "Synthetic Head", dueAt: "2026-12-16T00:00:00Z" } });
  expect(html).toContain(t("orgChange.submit.next", { role: t("orgChange.chain.decidedBy", { role: t("enum.approvalRole.org_unit_head"), name: "Synthetic Head" }) }));
  expect(html).toContain(t("orgChange.preflight.code.ACCESS_ENDS", { count: 2 }));
  expect(html).not.toContain("Overlaps a pay close");
  // Nothing is said about the line, and nothing asked, where the check gave neither.
  const bare = card({ kind: "submit" }, draft);
  expect(bare).not.toContain(t("composer.section.approvals"));
  expect(bare).not.toContain('type="checkbox"');
});

test("a draft waits to be submitted while its check runs again, so an edit just saved is not refused as unread", () => {
  const draft = { ...d, status: "DRAFT", approvalSteps: [] } as unknown as OrgChangeDetail;
  const submit = (checking: boolean) => card({ kind: "submit" }, draft, { checking }).match(/<button[^>]*type="submit"[^>]*>/)![0];
  expect(submit(true)).toContain("disabled");
  expect(submit(false)).not.toContain("disabled");
});

test("a change in approval offers Withdraw to its drafter and to whoever administers org changes, and to nobody else", () => {
  expect(card({ kind: "awaitDecision", step, drafter: true, withdraw: true })).toContain(`>${t("orgChange.withdraw")}<`);
  expect(card({ kind: "awaitDecision", step, drafter: false, withdraw: true })).toContain(`>${t("orgChange.withdraw")}<`);
  const others = card({ kind: "awaitDecision", step, drafter: false, withdraw: false });
  expect(others).not.toContain(`>${t("orgChange.withdraw")}<`);
  expect(card({ kind: "awaitDecision", step, drafter: true, withdraw: true })).not.toContain("cannot be withdrawn");
});

test("a lone administrator deciding through the sole-holder card can still withdraw the change", () => {
  const solo = { ...d, sole_holder_decision: { step_id: "s1" } } as unknown as OrgChangeDetail;
  const html = renderToStaticMarkup(
    <ChangeNextStep d={solo} s={{ kind: "awaitDecision", step, drafter: true, withdraw: true }} title="Sales team merge" n={{ unit: () => undefined, region: () => undefined, branch: () => undefined }} today="2026-12-11" hold={false} editor={null}
      refetch={async () => ({})} onNote={() => {}} onReopen={() => {}} onEdit={() => {}} onPreflight={() => {}} />,
  );
  expect(html).toContain('data-card="sole-holder"');
  expect(html).toContain(`>${t("orgChange.withdraw")}<`);
});

test("whoever decides after the effective date reads that the change takes effect on the day it is approved", () => {
  const late = { ...d, effectiveDate: "2026-12-01" } as OrgChangeDetail;
  const said = t("orgChange.lapsed", { date: fmtDate("2026-12-01") });
  const deciding: NextStep = { kind: "decide", step, n: 1, total: 1, drafter: false, withdraw: false } as unknown as NextStep;
  expect(card({ kind: "awaitDecision", step, drafter: true, withdraw: false }, late)).toContain(said);
  expect(card(deciding, late)).toContain(said);
  expect(card(deciding, late)).toContain(t("orgChange.decide.approve.last", { date: fmtDate("2026-12-11") }));
  expect(card(deciding, { ...late, sole_holder_decision: { step_id: "s1" } } as unknown as OrgChangeDetail)).toContain(said);
  // A draft says it in the one sentence about what submitting does.
  const draft = card({ kind: "submit" }, { ...late, status: "DRAFT" } as unknown as OrgChangeDetail);
  expect(draft).toContain(t("orgChange.next.draft.consequence.lapsed", { date: fmtDate("2026-12-01") }));
  expect(draft).not.toContain(said);
  expect(draft).not.toContain(t("orgChange.next.draft.consequence"));
  expect(card(deciding)).not.toContain(t("orgChange.lapsed", { date: fmtDate("2099-01-01") }));
  expect(card(deciding)).toContain(t("orgChange.decide.approve.last", { date: fmtDate("2099-01-01") }));
});

test("whoever decides sees what the check found and what else is open to the department above the decision", () => {
  const warnings = [{ code: "OTHER_OPEN_CHANGE", label: "", count: 2, changes: [{ id: "c2", code: "OC-2", effectiveDate: "2099-02-01" }] }, { code: "CHECKED_IN_PART", label: "" }];
  const met = { ...d, preflight: { warnings } } as unknown as OrgChangeDetail;
  const deciding = { kind: "decide", step, n: 1, total: 1, drafter: false, withdraw: false } as unknown as NextStep;
  const html = card(deciding, met);
  const said = [t("orgChange.preflight.code.OTHER_OPEN_CHANGE", { count: 2 }), "OC-2", t("orgChange.preflight.other.hidden", { count: 1 }), t("orgChange.preflight.code.CHECKED_IN_PART"), t("orgChange.decide.step", { role: t("enum.approvalRole.hr"), n: 1, total: 1 })];
  expect(said.map((x) => html.indexOf(x))).toEqual(said.map((x) => html.indexOf(x)).toSorted((a, b) => a - b));
  expect(html.indexOf(said[0]!)).toBeGreaterThan(-1);
  expect(card(deciding, { ...met, sole_holder_decision: { step_id: "s1" } } as unknown as OrgChangeDetail)).toContain(said[0]);
  expect(card({ kind: "awaitDecision", step, drafter: true, withdraw: false }, met)).not.toContain(said[0]);
});

test("a withdrawn change says who withdrew it and why; a cancelled draft says who cancelled it", () => {
  const ended = (fromStatus: string) => card({ kind: "cancelled" }, {
    ...d, status: "CANCELLED", events: [{ at: "2026-12-11T00:00:00Z", actor: "u-ops", actorName: "Kim", action: "cancel", fromStatus, toStatus: "CANCELLED", reason: "Unit merged" }],
  } as unknown as OrgChangeDetail);
  const withdrawn = ended("IN_APPROVAL");
  expect(withdrawn).toContain(t("orgChange.withdrawnBy", { name: "Kim" }));
  expect(withdrawn).toContain("Unit merged");
  expect(ended("DRAFT")).toContain(t("orgChange.cancelledBy", { name: "Kim" }));
});

test("only another's withdrawal waits for a reason, because its drafter is told it", () => {
  const dialog = (me: string, change = d) => {
    session.me = me;
    return renderToStaticMarkup(<CancelDialog d={change} title="Sales team merge" scheduled={false} open onClose={() => {}} refetch={async () => ({})} onNote={() => {}} />);
  };
  const own = dialog("u-maker");
  expect(own).toContain(t("orgChange.withdraw"));
  expect(own).toContain(t("orgChange.withdraw.consequence", { title: "Sales team merge" }));
  expect(own).not.toContain(t("orgChange.cancel"));
  for (const html of [own, dialog("u-maker", { ...d, status: "DRAFT" }), dialog("u-ops", { ...d, status: "DRAFT" })]) {
    expect(html).not.toContain("<textarea");
    expect(html).not.toContain(t("orgChange.withdraw.needReason"));
  }
  const other = dialog("u-ops");
  expect(other).toContain(t("orgChange.withdraw.consequence.other", { title: "Sales team merge" }));
  expect(other).toContain(t("orgChange.withdraw.needReason"));
  // The reason stops at what the change keeps, and counts toward it as it is typed.
  expect(other).toMatch(/<textarea[^>]*maxLength="4000"/);
  expect(other).toContain(t("uiReason.count", { count: 0, max: 4000 }));
});
