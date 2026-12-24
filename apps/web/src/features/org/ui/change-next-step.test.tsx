// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { OrgChangeDetail } from "@console/api/pending";
import type { NextStep } from "../present";
import { ChangeNextStep } from "./change-next-step";
import { CancelDialog } from "./cancel-dialog";

const session = vi.hoisted(() => ({ me: "u-maker" }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ mutate: vi.fn(), isPending: false }) }));
vi.mock("../api", async (original) => ({ ...(await original<typeof import("../api")>()), me: () => session.me }));
vi.mock("@tanstack/react-router", async (original) => ({ ...(await original<typeof import("@tanstack/react-router")>()), Link: (p: { to: string; children?: React.ReactNode }) => <span data-to={p.to}>{p.children}</span> }));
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
const card = (s: NextStep, change: OrgChangeDetail = d) => renderToStaticMarkup(
  <ChangeNextStep d={change} s={s} title="Sales team merge" n={{ unit: () => undefined, region: () => undefined, branch: () => undefined }} today="2026-12-11" hold={false} editor={null}
    refetch={async () => ({})} onNote={() => {}} onReopen={() => {}} onEdit={() => {}} onPreflight={() => {}} />,
);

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

test("a withdrawn change says who withdrew it and why; a cancelled draft says who cancelled it", () => {
  const ended = (fromStatus: string) => card({ kind: "cancelled" }, {
    ...d, status: "CANCELLED", events: [{ at: "2026-12-11T00:00:00Z", actor: "u-ops", actorName: "Kim", action: "cancel", fromStatus, toStatus: "CANCELLED", reason: "Unit merged" }],
  } as unknown as OrgChangeDetail);
  const withdrawn = ended("IN_APPROVAL");
  expect(withdrawn).toContain(t("orgChange.withdrawnBy", { name: "Kim" }));
  expect(withdrawn).toContain("Unit merged");
  expect(ended("DRAFT")).toContain(t("orgChange.cancelledBy", { name: "Kim" }));
});

test("withdrawing says what it does and waits for a reason; another's withdrawal says the drafter is told", () => {
  const dialog = (me: string) => {
    session.me = me;
    return renderToStaticMarkup(<CancelDialog d={d} title="Sales team merge" scheduled={false} open onClose={() => {}} refetch={async () => ({})} onNote={() => {}} />);
  };
  const own = dialog("u-maker");
  expect(own).toContain(t("orgChange.withdraw"));
  expect(own).toContain(t("orgChange.withdraw.consequence", { title: "Sales team merge" }));
  expect(own).toContain(t("orgChange.withdraw.needReason"));
  expect(own).not.toContain(t("orgChange.cancel"));
  expect(dialog("u-ops")).toContain(t("orgChange.withdraw.consequence.other", { title: "Sales team merge" }));
  // The reason stops at what the change keeps, and counts toward it as it is typed.
  expect(own).toMatch(/<textarea[^>]*maxLength="4000"/);
  expect(own).toContain(t("uiReason.count", { count: 0, max: 4000 }));
});
