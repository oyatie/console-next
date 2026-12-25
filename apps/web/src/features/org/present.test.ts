import { beforeAll, expect, test } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { OPEN_CHANGE_STATUSES } from "./api";
import { ORG_CHANGE_STATUS, labeled } from "../../lib/labels";
import { approvedNote, findingText } from "../../reference/org/domain/found";
import { awaitingRedraft, changeRail, changeStatus, changeTitle, datePresets, dateStops, editableChange, eventTitle, historyLines, headRefusal, nextStep, reasonNote, reasonText, type Names } from "./present";

type Detail = components["schemas"]["OrgChangeDetail"];
type Step = components["schemas"]["OrgChangeApprovalStep"];

beforeAll(() => loadCatalog("ko"));

const UNIT = "e47d8645-a435-4007-a0eb-6e111067cfe1";
const names: Names = {
  unit: (id) => (id === UNIT ? "채용팀" : undefined),
  region: (id) => (id === "r1" ? "수도권" : undefined),
  branch: (id) => (id === "b1" ? "서면점" : undefined),
};
const step = (n: number, decision: Step["decision"] = "PENDING", decidedBy?: string): Step => ({
  id: `s${n}`,
  stepOrder: n,
  roleKey: (["hr", "finance", "legal", "executive"] as const)[n - 1]!,
  decision,
  decidedBy,
  decidedByName: decidedBy ? "이임원" : null,
});
const change = (x: Partial<Detail>): Detail => ({
  id: "c1",
  code: "OC-2026-0005",
  kind: "DISSOLVE",
  status: "DRAFT",
  target: { kind: "ORG_UNIT", ref: UNIT, label: `OrgUnit ${UNIT}` },
  effectiveDate: "2026-11-02",
  reason: "통합",
  headcount: 2,
  siteCount: 0,
  teamCount: 1,
  draftedBy: "u-admin",
  draftedByName: "김인사",
  createdAt: "2026-10-01T00:00:00Z",
  updatedAt: "2026-10-01T00:00:00Z",
  proposal: [{ op: "DISSOLVE_ORG_UNIT", orgUnitId: UNIT }],
  approvalSteps: [],
  settlementItems: [],
  events: [],
  ...x,
});

test("a title names the unit, never a raw id (D1)", () => {
  expect(changeTitle(change({}), names)).toBe("채용팀 폐지");
  // The server's label is "OrgUnit <uuid>" and the ref may be free-form: the op's id still resolves.
  expect(changeTitle(change({ target: { kind: "ORG_UNIT", ref: "x", label: `OrgUnit ${UNIT}` } }), names)).toBe("채용팀 폐지");
  // A summary has no proposal: the uuid inside the label resolves.
  expect(changeTitle({ ...change({ target: { kind: "ORG_UNIT", ref: "x", label: `OrgUnit ${UNIT}` } }), proposal: undefined }, names)).toBe("채용팀 폐지");
  // A create's ref is its parent: the new name comes from the op, or from the label.
  expect(changeTitle(change({ kind: "NEW", target: { kind: "ORG_UNIT", ref: UNIT, label: "인재개발팀" }, proposal: [{ op: "CREATE_ORG_UNIT", kind: "TEAM", parentId: UNIT, name: "인재개발팀" }] }), names)).toBe("인재개발팀 신설");
  expect(changeTitle(change({ kind: "DISSOLVE", target: { kind: "BRANCH", ref: "b1", label: "Branch b1" }, proposal: [{ op: "DEACTIVATE_BRANCH", branchId: "b1" }] }), names)).toBe("서면점 폐쇄");
  expect(changeTitle(change({ target: { kind: "ORG_UNIT", ref: "x", label: "OrgUnit 00000000-0000-0000-0000-000000000000" }, proposal: [] }), names)).toBe("조직 변경 OC-2026-0005");
});

test("the rail has no precheck step and counts approvals (D6), and fails where the change ended", () => {
  const r = changeRail(change({ status: "IN_APPROVAL", approvalSteps: [step(1, "APPROVED"), step(2), step(3), step(4)] }));
  expect(r.steps.map((s) => s.label)).toEqual(["초안", "결재 1/4", "승인", "반영 · 2026. 11. 02."]);
  expect(r.current).toBe("approval");
  const rejected = changeRail(change({ kind: "NEW", status: "REJECTED", approvalSteps: [step(1, "APPROVED"), step(2, "REJECTED"), step(3), step(4)] }));
  expect(rejected).toMatchObject({ current: "approval", failed: true });
  expect(rejected.steps[1]!.label).toBe("결재 1/4 · 반려됨");
  expect(changeRail(change({ status: "PRECHECKED" })).current).toBe("draft");
  // A change withdrawn from approval stopped at its approval, not at its draft; a cancelled draft stopped at its draft.
  const cancel = (fromStatus: string) => ({ at: "2026-10-03T00:00:00Z", actor: "u", actorName: "Kim", action: "cancel", fromStatus, toStatus: "CANCELLED", reason: "Reorganised" });
  const withdrawn = changeRail(change({ status: "CANCELLED", approvalSteps: [step(1, "APPROVED"), step(2), step(3), step(4)], events: [cancel("IN_APPROVAL")] }));
  expect(withdrawn).toMatchObject({ current: "approval", failed: true });
  expect(withdrawn.steps.map((s) => s.label).slice(0, 2)).toEqual([t("orgChange.rail.draft"), t("orgChange.rail.withdrawn", { n: 1, total: 4 })]);
  expect(changeRail(change({ status: "CANCELLED", events: [cancel("DRAFT")] }))).toMatchObject({ current: "draft", failed: true, steps: [{ label: t("orgChange.rail.cancelled") }, expect.anything(), expect.anything()] });
  // Without its approval steps a withdrawn change still says it was cancelled, on a step the rail draws.
  expect(changeRail(change({ status: "CANCELLED", events: [cancel("IN_APPROVAL")] }))).toMatchObject({ current: "draft", failed: true, steps: [{ label: t("orgChange.rail.cancelled") }, expect.anything(), expect.anything()] });
});

test("without approval (decisions #26) the rail never says 결재 or 승인, and a 폐지 has no tick list (regression: org-03, org-05)", () => {
  const scheduled = changeRail(change({ status: "APPROVED" }));
  expect(scheduled.steps.map((s) => s.label)).toEqual(["초안", "예약 · 2026. 11. 02.", "반영 · 2026. 11. 02."]);
  expect(scheduled.current).toBe("approved");
  // The schedule tried and was refused: it stopped at applying, until a new date is set.
  const event = (action: string) => ({ at: "2026-11-02T00:05:00Z", actor: "u", actorName: null, action });
  const late = change({ status: "APPROVED", events: [event("effectuate.refused")] });
  expect(changeRail(late)).toMatchObject({ current: "applied", failed: true });
  expect(changeRail(late).steps.at(-1)!.label).toBe(t("orgChange.rail.refused", { date: fmtDate("2026-11-02") }));
  expect(changeStatus({ ...late, refused: true })).toEqual({ label: t("orgChange.status.refused"), tone: "danger" });
  const moved = change({ status: "APPROVED", events: [event("effectuate.refused"), event("reschedule")] });
  expect(changeRail(moved)).toMatchObject({ current: "approved", failed: false });
  expect(changeStatus({ ...late, status: "APPLIED" })).toEqual(labeled(ORG_CHANGE_STATUS, "APPLIED"));
  const applied = changeRail(change({ status: "APPLIED" }));
  expect(applied.steps.map((s) => s.label).join(" ")).not.toMatch(/결재|승인|기안|상신|정리/);
  expect(applied.current).toBe("applied");
});

test("the next step follows status, rights, the drafter rule and the effective date", () => {
  const all = () => true;
  const steps = [step(1, "APPROVED", "u-exec"), step(2), step(3), step(4)];
  expect(nextStep(change({}), { me: "u-admin", can: all, today: "2026-10-02" }).kind).toBe("submit");
  expect(nextStep(change({}), { me: "u-admin", can: () => false, today: "2026-10-02" }).kind).toBe("draftReadOnly");
  expect(nextStep(change({ status: "IN_APPROVAL", approvalSteps: steps }), { me: "u-admin", can: () => false, today: "2026-10-02" })).toMatchObject({ kind: "awaitDecision", drafter: true, withdraw: true });
  // Whoever administers org changes may withdraw another's change in approval; drafting rights alone may not.
  const inApproval = change({ status: "IN_APPROVAL", approvalSteps: steps });
  expect(nextStep(inApproval, { me: "u-ops", can: (f) => f === "org_change_apply", today: "2026-10-02" })).toMatchObject({ kind: "awaitDecision", drafter: false, withdraw: true });
  expect(nextStep(inApproval, { me: "u-ops", can: (f) => f === "org_change_draft", today: "2026-10-02" })).toMatchObject({ kind: "awaitDecision", withdraw: false });
  expect(nextStep(inApproval, { me: "u-exec", can: (f) => f === "org_change_approve", today: "2026-10-02" })).toMatchObject({ kind: "decide", withdraw: false });
  expect(nextStep(change({ status: "IN_APPROVAL", approvalSteps: steps }), { me: "u-exec", can: all, today: "2026-10-02" })).toMatchObject({
    kind: "decide",
    withdraw: true,
    n: 2,
    total: 4,
    prevByMe: true,
    step: { id: "s2" },
    next: { id: "s3" },
  });
  // org-02: a scheduled change can be moved or cancelled by whoever may propose it (no approval), or an applier.
  expect(nextStep(change({ status: "APPROVED" }), { me: "u-admin", can: all, today: "2026-10-02" })).toEqual({ kind: "scheduled", days: 31, canTouch: true });
  const drafterOnly = (f: string) => f === "org_change_draft";
  expect(nextStep(change({ status: "APPROVED" }), { me: "u-admin", can: drafterOnly, today: "2026-10-02" })).toEqual({ kind: "scheduled", days: 31, canTouch: true });
  expect(nextStep(change({ status: "APPROVED" }), { me: "u-admin", can: drafterOnly, today: "2026-10-02", routed: true })).toEqual({ kind: "scheduled", days: 31, canTouch: false });
  expect(nextStep(change({ status: "APPROVED" }), { me: "u-admin", can: all, today: "2026-11-02" })).toEqual({ kind: "scheduled", days: 0, canTouch: true });
  expect(nextStep(change({ status: "APPROVED" }), { me: "u-admin", can: () => false, today: "2026-11-02" }).kind).toBe("awaitApply");
  expect(nextStep(change({ status: "REJECTED", approvalSteps: steps }), { me: "u-admin", can: all, today: "2026-11-02" }).kind).toBe("redraft");
  // Archiving is offered only while settling: never on an applied change (D16).
  expect(nextStep(change({ status: "APPLIED" }), { me: "u-admin", can: all, today: "2026-11-02" }).kind).toBe("applied");
});

test("a change returned for changes is open, and only its drafter edits and resubmits it", () => {
  const all = () => true;
  const returned = change({ status: "RETURNED", approvalSteps: [step(1, "RETURNED", "u-exec"), step(2)] });
  expect(OPEN_CHANGE_STATUSES).toContain("RETURNED");
  expect(editableChange(returned, returned.draftedBy)).toBe(true);
  expect(editableChange(returned, "u-exec")).toBe(false);
  expect(editableChange(returned, undefined)).toBe(false);
  expect(nextStep(returned, { me: returned.draftedBy, can: all, today: "2026-10-02" })).toEqual({ kind: "submit" });
  expect(nextStep(returned, { me: "u-exec", can: all, today: "2026-10-02" })).toEqual({ kind: "returnedReadOnly" });
  expect(nextStep(returned, { me: returned.draftedBy, can: () => false, today: "2026-10-02" })).toEqual({ kind: "returnedReadOnly" });
  expect(changeRail(returned).current).toBe("draft");
});

test("the same act done again on one day is one line of the history, dated by the last time", () => {
  const e = (at: string, action: string, reason?: string) => ({ at, actor: "u", actorName: "Hana Kim", action, reason });
  const edited = t("orgChange.event.update", { actor: "Hana Kim" });
  const lines = historyLines([
    e("2026-10-01T00:00:00Z", "create"), e("2026-10-01T01:00:00Z", "draft.update"), e("2026-10-01T02:00:00Z", "draft.update"), e("2026-10-01T03:00:00Z", "draft.update"),
    // 00:30 the next day in Korea.
    e("2026-10-01T15:30:00Z", "draft.update"),
    e("2026-10-01T16:00:00Z", "reschedule", "effectiveDate=2026-11-09"), e("2026-10-01T17:00:00Z", "reschedule", "effectiveDate=2026-11-10"),
  ]);
  expect(lines.map((x) => [x.at.slice(11, 13), x.title])).toEqual([
    ["17", eventTitle(e("", "reschedule", "effectiveDate=2026-11-10")).title], ["16", eventTitle(e("", "reschedule", "effectiveDate=2026-11-09")).title],
    ["15", edited], ["03", t("orgChange.event.times", { what: edited, count: 3 })], ["00", eventTitle(e("", "create")).title],
  ]);
});

test("history drops the server's system reasons except a cancellation's (D2)", () => {
  const e = { at: "2026-10-01T00:00:00Z", actor: "u", actorName: "김인사" };
  expect(eventTitle({ ...e, action: "create", reason: "Dissolve org unit" })).toEqual({ title: "김인사님이 조직 변경을 작성했습니다", detail: undefined });
  // decisions #26: a submit under approval.policy none records the change; nothing is 상신 (regression: org-03).
  expect(eventTitle({ ...e, action: "submit", fromStatus: "DRAFT", toStatus: "APPROVED", reason: "approval.policy=none" }).title).toBe("김인사님이 조직 변경을 기록했습니다");
  expect(eventTitle({ ...e, action: "access.choose" }).title).toBe(t("orgChange.event.access", { actor: e.actorName }));
  expect(eventTitle({ ...e, action: "reschedule", reason: "effectiveDate=2026-11-09" }).title).toBe(t("orgChange.event.reschedule", { actor: e.actorName, date: fmtDate("2026-11-09") }));
  expect(eventTitle({ ...e, action: "date.passed", reason: "2026-10-26/2026-11-09" })).toEqual({ title: t("orgChange.event.datePassed", { was: fmtDate("2026-10-26"), date: fmtDate("2026-11-09") }) });
  expect(eventTitle({ ...e, action: "cancel", fromStatus: "APPROVED", reason: "일정 변경" })).toEqual({ title: "김인사님이 예약을 취소했습니다", detail: "일정 변경" });
  expect(eventTitle({ ...e, action: "effectuate.refused", reason: "transfer_cross_entity" })).toEqual({ title: t("orgChange.event.refused"), detail: "transfer_cross_entity" });
  expect(eventTitle({ ...e, action: "cancel", reason: "중복" })).toEqual({ title: "김인사님이 조직 변경을 취소했습니다", detail: "중복" });
  expect(eventTitle({ ...e, action: "cancel", fromStatus: "IN_APPROVAL", reason: "Reorganised" })).toEqual({ title: t("orgChange.event.withdraw", { actor: e.actorName }), detail: "Reorganised" });
  expect(eventTitle({ ...e, action: "step.decide", reason: "finance:REJECTED" }).title).toBe("김인사님이 재무 결재를 반려했습니다");
  expect(eventTitle({ ...e, action: "submit", toStatus: "IN_APPROVAL" }).title).toBe("김인사님이 조직 변경을 상신했습니다");
});

test("date presets resolve to working days, the immediate value last", () => {
  // 2026-10-02 is a Friday; 1 Nov 2026 is a Sunday.
  expect(datePresets("2026-10-02").map((p) => p.date)).toEqual(["2026-11-02", "2026-10-05", "2026-10-02"]);
});

test("awaitingRedraft: my rejected changes no other change of mine supersedes", () => {
  const mine = [
    change({ id: "a", status: "REJECTED" }),
    change({ id: "b", status: "REJECTED" }),
    change({ id: "b2", status: "DRAFT", supersedesId: "b" }),
    change({ id: "c", status: "IN_APPROVAL" }),
  ];
  expect(awaitingRedraft(mine).map((c) => c.id)).toEqual(["a"]);
  // A redraft on screen settles its original even when `mine` was read before the redraft existed.
  expect(awaitingRedraft(mine, [change({ id: "a2", status: "IN_APPROVAL", supersedesId: "a" })]).map((c) => c.id)).toEqual([]);
});

test("an immediate applied change has no reservation step", () => {
  const d = change({ status: "APPLIED", effectiveDate: "2026-11-02", createdAt: "2026-11-01T15:00:00Z" });
  expect(changeRail(d).steps.map(s => s.label).join(" ")).not.toContain("예약");
});
test.each(["NEW", "REORG", "DISSOLVE"] as const)("a %s reason code reads as its label and is not an editable note", kind => {
  const d = change({ kind, reason: kind });
  expect(reasonText(d)).toBe(t(`enum.orgChangeKind.${kind}`));
  expect(reasonText(d)).not.toBe(kind);
  expect(reasonNote(d)).toBe("");
});

test.each(["조직 운영 계획", "REORG"])("a written reason stays verbatim: %s", reason => {
  const d = change({ kind: "NEW", reason });
  expect(reasonText(d)).toBe(reason);
  expect(reasonNote(d)).toBe(reason);
});

test("a finding is said in the reader's language, and in the server's words only where the catalog has none", () => {
  for (const code of ["assignment_starts_on_move_date", "employee_unassigned", "lifecycle_schedule_conflict", "assignment_after_move", "workplace_not_open", "transfer_cross_entity", "entity_change_needs_group_transfer"])
    expect(findingText({ code, label: "raw" }), code).not.toContain("raw");
  expect(findingText({ code: "SOMETHING_NEW", label: "raw" })).toBe("raw");
  expect(dateStops(["assignment_starts_on_move_date"])).toContain(t("orgChange.refused.code.assignment_starts_on_move_date"));
});

test("the last approval says which day applies and what keeps the change from it, the others only that they are recorded", () => {
  const seen = { preflight: { warnings: [{ code: "FREEZE_WINDOW_REVIEW", label: "" }] } } as never;
  const now = (status: string, blockers: object[] = []) => ({ status, effectiveDate: "2026-12-24", preflight: { blockers, warnings: [{ code: "FREEZE_WINDOW_REVIEW", label: "Closed" }] } }) as never;
  expect(approvedNote(seen, "Approved", now("IN_APPROVAL"))).toEqual({ message: "Approved" });
  expect(approvedNote(seen, "Approved")).toEqual({ message: "Approved" });
  const applies = t("orgChange.decided.applies", { date: fmtDate("2026-12-24") });
  expect(approvedNote(seen, "Approved", now("APPROVED"))).toEqual({ message: `Approved · ${applies}`, tone: undefined });
  const stopped = now("APPROVED", [{ code: "ORG_UNIT_UNAVAILABLE", label: "" }]);
  // What stands in the way has a line of its own, and says that the drafter is the one who can repair it.
  expect(approvedNote(seen, "Approved", stopped)).toEqual({ message: `Approved · ${applies}\n${t("orgChange.preflight.code.ORG_UNIT_UNAVAILABLE")}`, tone: "warn" });
});

test("a check that ran only in part is said again with the approval, also when the submission's did", () => {
  const partly = { blockers: [], warnings: [{ code: "CHECKED_IN_PART", label: "" }] };
  const d = { preflight: partly } as never;
  expect(approvedNote(d, "Approved", { status: "APPROVED", effectiveDate: "2026-12-24", preflight: partly } as never).message).toContain(t("orgChange.preflight.code.CHECKED_IN_PART"));
});

test.each(["head_appointment_ended", "valid_to_after_current_end"] as const)("an end the server refuses as %s is explained in the panel's words", code => {
  expect(headRefusal(code)).toBe(t(`org.heads.refused.${code}`));
});
