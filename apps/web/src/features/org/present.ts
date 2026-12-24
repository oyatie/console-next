// How an org change reads: its title, its operations, its history, its rail and the next step it asks of the viewer.
// changeTitle may move to reference/org/present.ts when the tree (W0) needs it too.
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { APPROVAL_ROLE, ORG_CHANGE_KIND, ORG_CHANGE_STATUS, actor, label, labeled } from "../../lib/labels";
import { labelTitle, opsTitle, subjectOf, type Names } from "./domain/change-title";
import { todayKst } from "../../lib/pure/today";
import { addDays, daysBetween, nextWeekday } from "../../ui/date/days";
import { ownRefusal } from "../../reference/crud/present";
import { ApiError } from "../../reference/authz/api";

type Detail = components["schemas"]["OrgChangeDetail"];
type Summary = components["schemas"]["OrgChangeSummary"];
type Op = components["schemas"]["OrgProposalOp"];
type Step = components["schemas"]["OrgChangeApprovalStep"];
type Item = components["schemas"]["OrgChangeSettlementItem"];
type Event = components["schemas"]["OrgChangeEvent"];
export type PlannedStep = NonNullable<Detail["plannedSteps"]>[number];

export { dissolvedName, type Names } from "./domain/change-title";

// shortcut: the API stores a kind code in reason for note-free changes; use reasonCode + note once served.
export const reasonNote = (d: Pick<Detail, "kind" | "reason">): string => d.reason === d.kind ? "" : d.reason;
export const reasonText = (d: Pick<Detail, "kind" | "reason">): string => reasonNote(d) || label(ORG_CHANGE_KIND, d.kind);

/**
 * The change as a short phrase, the same in the list, the record and its receipts: what its ops do when it has them
 * (org-25); a list row (no ops) reads the title it was drafted with, else the unit name and the kind verb.
 */
export function changeTitle(c: Summary & { proposal?: Op[] }, n: Names): string {
  const byOps = c.proposal && opsTitle(c.proposal, n);
  if (byOps) return t(`orgChange.title.${byOps.kind}`, byOps.values);
  const name = subjectOf(c, n);
  if (!name) return t("orgChange.title.fallback", { code: c.code });
  const drafted = labelTitle(c, name);
  if (drafted) return drafted;
  if (c.kind === "DISSOLVE" && c.target.kind === "BRANCH") return t("orgChange.title.DISSOLVE.branch", { name });
  return t(`orgChange.title.${c.kind}`, { name });
}

/**
 * My rejected changes still waiting for a redraft: a redraft names the change it replaces (`supersedesId`), so
 * a rejected change no other change of mine supersedes is still mine to act on. `seen` is any other rows on screen:
 * a redraft among them settles its original even while `mine` is an older read.
 */
export const awaitingRedraft = <C extends Summary>(mine: readonly C[], seen: readonly Pick<Summary, "supersedesId">[] = []): C[] => {
  const redrafted = new Set([...mine, ...seen].map((c) => c.supersedesId));
  return mine.filter((c) => c.status === "REJECTED" && !redrafted.has(c.id));
};

export { describeOp } from "../../reference/org/present";

// The change's own event actions (orgchange insert_event), not its audit actions (org_change.*).
const EVENT = {
  create: "orgChange.event.create",
  reschedule: "orgChange.event.reschedule",
  "draft.update": "orgChange.event.update",
  submit: "orgChange.event.submit",
  effectuate: "orgChange.event.effectuate",
  "settlement.complete": "orgChange.event.settle",
  archive: "orgChange.event.archive",
  cancel: "orgChange.event.cancel",
} as const;

/**
 * Timeline wording: who did what. `step.decide` carries `<roleKey>:<DECISION>` in its reason. Only a
 * cancellation keeps its reason as detail: the server's create and update reasons are system text (D2).
 */
export function eventTitle(e: Event): { title: string; detail?: string } {
  const who = actor(e.actorName);
  if (e.action === "step.decide" && e.reason) {
    const [role = "", decision = ""] = e.reason.split(":");
    if (decision === "APPROVED" || decision === "REJECTED")
      return { title: t(decision === "APPROVED" ? "orgChange.event.approved" : "orgChange.event.rejected", { actor: who, role: label(APPROVAL_ROLE, role) }) };
  }
  // decisions #26: under approval.policy none a submit records (and applies or schedules) the change; nothing is submission.
  if (e.action === "submit" && e.reason === "approval.policy=none") return { title: t("orgChange.event.recorded", { actor: who }) };
  if (e.action === "cancel" && e.fromStatus === "APPROVED") return { title: t("orgChange.event.unschedule", { actor: who }), detail: e.reason };
  if (e.action === "cancel" && e.fromStatus === "IN_APPROVAL") return { title: t("orgChange.event.withdraw", { actor: who }), detail: e.reason };
  if (e.action === "date.passed") {
    const [was = "", date = ""] = (e.reason ?? "").split("/");
    return { title: t("orgChange.event.datePassed", { was: fmtDate(was), date: fmtDate(date) }) };
  }
  if (e.action === "effectuate.refused") return { title: t("orgChange.event.refused"), detail: refusedText(e) };
  const id = EVENT[e.action as keyof typeof EVENT] as (typeof EVENT)[keyof typeof EVENT] | undefined;
  const detail = e.action === "cancel" ? e.reason : undefined;
  const date = e.action === "reschedule" ? fmtDate(e.reason?.replace("effectiveDate=", "") ?? "") : undefined;
  if (id) return { title: t(id, { actor: who, date }), detail };
  return { title: t("orgChange.event.other", { actor: who, what: e.toStatus ? labeled(ORG_CHANGE_STATUS, e.toStatus).label : e.action }), detail };
}

// the chain is the server's fixed hr → finance → legal → executive; read it from the change once routes exist (BW-01).
const CHAIN = 4;

/** A change goes through approval when it has steps or is, or was, in approval; otherwise (the default) it is written and applied. */
const isRouted = (d: Pick<Detail, "approvalSteps" | "status">) =>
  d.approvalSteps.length > 0 || d.status === "IN_APPROVAL" || d.status === "REJECTED";

/** Who a pending step waits on: the person it names, or their delegate with the name they act for. */
export const stepName = (s: { assignedUserName?: string | null; assignedDelegateName?: string | null }) =>
  s.assignedDelegateName ? t("orgChange.delegate", { name: s.assignedDelegateName, for: s.assignedUserName ?? "—" }) : s.assignedUserName;

/** An approval step by its role, with the person's name where one is known. */
export function stepWho(s: { roleKey: string }, name?: string | null) {
  const role = label(APPROVAL_ROLE, s.roleKey);
  return name ? t("orgChange.chain.decidedBy", { role, name }) : role;
}

/** The catalog's words for a code; a recorded refusal keeps it in capitals. */
function codeText(code = "") {
  const own = [code, code.toLowerCase()].flatMap((c) => [`orgChange.preflight.code.${c}`, `orgChange.refused.code.${c}`, `common.failed.code.${c}`]).find(isMessageId);
  return own && t(own, { count: 0 });
}

/** A check's finding: the catalog's words for its code, else the server's. */
export function findingText(x: { code: string; label: string; count?: number }) {
  const own = [`orgChange.preflight.code.${x.code}`, `common.failed.code.${x.code}`].find(isMessageId);
  if (own) return t(own, { count: x.count ?? 0 });
  const label = codeText(x.code) ?? x.label;
  return x.count ? t("orgChange.preflight.item", { label, count: x.count }) : label;
}

type Refused = Pick<Event, "reason" | "reasonCode">;

/** What kept a due change from applying on the date it has now; what refused one it was moved from is over. */
export function refusalNow(d: Pick<Detail, "events" | "status">) {
  const last = d.status === "APPROVED" ? d.events.findLast((e) => e.action === "effectuate.refused" || e.action === "reschedule") : undefined;
  return last?.action === "effectuate.refused" ? last : undefined;
}

/** Whether only the day stood in the way: whoever moves must not have started somewhere on that same day. */
const dayOnly = (e: Refused) => e.reasonCode === "ASSIGNMENT_STARTS_ON_MOVE_DATE";

/** The day a refused change is moved to: the one after today, so that the move never applies it at once. */
export const dayAfterRefusal = (e: Refused, today: string) => dayOnly(e) ? addDays(today, 1) : undefined;

/** The same refusal met by hand, before the schedule has tried and recorded it. */
export function refusalMet(error: unknown): Refused | undefined {
  const met = error instanceof ApiError ? { reasonCode: error.code.toUpperCase() } : undefined;
  return met && dayOnly(met) ? met : undefined;
}

/** Why a due change could not apply. */
export const refusedText = (e: Refused) =>
  dayOnly(e) ? t("orgChange.scheduled.refused.assignment") : codeText(e.reasonCode) ?? e.reason ?? "";

/** What only another change repairs: a scheduled one keeps its content, and its schedule tries it as it is. */
const LASTING = new Set(["ORG_UNIT_UNAVAILABLE", "ORG_UNIT_PARENT_UNAVAILABLE", "REGION_TARGET_UNAVAILABLE", "BRANCH_TARGET_UNAVAILABLE", "TRANSFER_CROSS_ENTITY", "ENTITY_CHANGE_NEEDS_GROUP_TRANSFER"]);

/** Whether a refused change that no other day helps can still apply by itself. */
export const refusedNext = (e: Refused) =>
  dayOnly(e) ? undefined : t(LASTING.has(e.reasonCode ?? "") ? "orgChange.scheduled.refused.stays" : "orgChange.scheduled.refused.waits");

/** Where the change stands; one its schedule could not apply says so, and not that it is scheduled. */
export const changeStatus = (d: Pick<Detail, "events" | "status">) =>
  refusalNow(d) ? { label: t("orgChange.status.refused"), tone: "danger" as const } : labeled(ORG_CHANGE_STATUS, d.status);

/** What stops a new date: the reasons the catalog knows, else only that the date does. */
export const dateStops = (codes: readonly string[]) =>
  t("orgChange.scheduled.blocked", { what: codes.map(codeText).filter(Boolean).join(" · ") || t("orgChange.scheduled.blocked.other") });

/** A receipt with what a new check found that the change did not show yet. A check cut short is said each time: it is another check. */
function checkedNote(d: Pick<Detail, "preflight">, done: string[], report?: Detail["preflight"]) {
  const known = d.preflight?.warnings.map((x) => x.code) ?? [];
  const found = [...(report?.blockers ?? []), ...(report?.warnings ?? [])].filter((x) => x.code === "CHECKED_IN_PART" || !known.includes(x.code));
  return { message: [...done, ...found.map(findingText)].join(" · "), tone: report?.blockers.length ? ("warn" as const) : undefined };
}

/** The receipt of a new date. It was checked before it was kept, so what the check found is said with it. */
export const rescheduledNote = (d: Pick<Detail, "code" | "preflight">, date: string, report?: Detail["preflight"]) =>
  checkedNote(d, [t("orgChange.receipt.rescheduled", { code: d.code, date: fmtDate(date) })], report);

/** The receipt of an approval. The last one says which day now applies and what keeps the change from it. */
export const approvedNote = (d: Pick<Detail, "preflight">, done: string, now?: Detail) =>
  now?.status === "APPROVED" ? checkedNote(d, [done, t("orgChange.decided.applies", { date: fmtDate(now.effectiveDate) })], now.preflight) : { message: done };

/** Who wrote the change and when: an approval document's drafter and drafting date only for a routed change, never on the default path. */
export const authorLabels = (d: Pick<Detail, "approvalSteps" | "status">) =>
  isRouted(d)
    ? { by: t("approvals.field.requester"), on: t("approvals.field.requestedAt") }
    : { by: t("orgChange.field.author"), on: t("orgChange.field.writtenOn") };

/**
 * The lifecycle rail. A change that goes through approval (it has steps): draft, approval n/4, approved, applied. Without
 * approval (decisions #26, the pilot default) there is no approval step: draft, scheduled for its date, applied. A legacy
 * dissolution stored before org-05 still shows its settlement. No fake precheck step (D6).
 */
export function changeRail(d: Detail): { steps: { key: string; label: string }[]; current: string; failed: boolean } {
  const routed = isRouted(d);
  const total = d.approvalSteps.length || CHAIN;
  const approved = d.approvalSteps.filter((s) => s.decision === "APPROVED").length;
  const settled = d.settlementItems.filter((i) => i.done).length;
  const date = fmtDate(d.effectiveDate);
  const refused = refusalNow(d) !== undefined;
  const submitted = d.events.find((e) => e.action === "submit")?.at ?? d.createdAt;
  const scheduled = d.status === "APPROVED" || d.effectiveDate > todayKst(new Date(submitted));
  // A change withdrawn from approval stopped at its approval, not at its draft.
  const withdrawn = routed && d.status === "CANCELLED" && [...d.events].reverse().find((e) => e.action === "cancel")?.fromStatus === "IN_APPROVAL";
  const steps = [
    { key: "draft", label: t(d.status === "CANCELLED" && !withdrawn ? "orgChange.rail.cancelled" : "orgChange.rail.draft") },
    ...(routed
      ? [
          { key: "approval", label: t(d.status === "REJECTED" ? "orgChange.rail.rejected" : withdrawn ? "orgChange.rail.withdrawn" : "orgChange.rail.approval", { n: approved, total }) },
          { key: "approved", label: t("orgChange.rail.approved") },
        ]
      : scheduled ? [{ key: "approved", label: t("orgChange.rail.scheduled", { date }) }] : []),
    { key: "applied", label: t(refused ? "orgChange.rail.refused" : "orgChange.rail.applied", { date }) },
    ...(d.settlementItems.length > 0
      ? [
          { key: "settling", label: t("orgChange.rail.settling", { n: settled, total: d.settlementItems.length }) },
          { key: "archived", label: t("orgChange.rail.archived") },
        ]
      : []),
  ];
  const current = withdrawn ? "approval" : ({ DRAFT: "draft", PRECHECKED: "draft", RETURNED: "draft", CANCELLED: "draft", IN_APPROVAL: "approval", REJECTED: "approval", APPROVED: routed || refused ? "applied" : "approved", APPLIED: "applied", SETTLING: "settling", ARCHIVED: "archived" } as Record<string, string>)[d.status] ?? "draft";
  return { steps, current, failed: refused || d.status === "REJECTED" || d.status === "CANCELLED" };
}

/** What the viewer can do next on this change (the next-step card). The server re-checks every command. */
export type NextStep =
  | { kind: "submit" }
  | { kind: "draftReadOnly" }
  | { kind: "returnedReadOnly" }
  | { kind: "decide"; step: Step; n: number; total: number; next?: Step; prev?: Step; prevByMe: boolean; withdraw: boolean }
  | { kind: "awaitDecision"; step: Step; drafter: boolean; withdraw: boolean }
  | { kind: "scheduled"; days: number; canTouch: boolean }
  | { kind: "awaitApply" }
  | { kind: "settle"; open: Item[]; canArchive: boolean }
  | { kind: "redraft"; step?: Step }
  | { kind: "rejected"; step?: Step }
  | { kind: "applied" }
  | { kind: "archived" }
  | { kind: "cancelled" };

type Feature = "org_change_draft" | "org_change_approve" | "org_change_apply";

/** A draft takes edits and submits; a change returned for changes does too, but only from its drafter. */
export const editableChange = (d: Pick<Detail, "status" | "draftedBy">, me: string | undefined) =>
  d.status === "DRAFT" || d.status === "PRECHECKED" || (d.status === "RETURNED" && !!me && d.draftedBy === me);

export function nextStep(d: Detail, ctx: { me?: string; can: (f: Feature) => boolean; today: string; routed?: boolean }): NextStep {
  const rejectedAt = d.approvalSteps.find((s) => s.decision === "REJECTED");
  switch (d.status) {
    case "DRAFT":
    case "PRECHECKED":
      return ctx.can("org_change_draft") ? { kind: "submit" } : { kind: "draftReadOnly" };
    case "RETURNED":
      // Returned for changes: the server lets only its drafter edit and resubmit it.
      return editableChange(d, ctx.me) && ctx.can("org_change_draft") ? { kind: "submit" } : { kind: "returnedReadOnly" };
    case "IN_APPROVAL": {
      const i = d.approvalSteps.findIndex((s) => s.decision === "PENDING");
      const step = d.approvalSteps[i]!;
      const drafter = d.draftedBy === ctx.me;
      // Its drafter withdraws it, and so does whoever administers org changes (the drafter is told why).
      const withdraw = !!ctx.me && (drafter || ctx.can("org_change_apply"));
      if (!ctx.me || drafter || !ctx.can("org_change_approve")) return { kind: "awaitDecision", step, drafter, withdraw };
      const prev = d.approvalSteps[i - 1];
      return { kind: "decide", step, n: i + 1, total: d.approvalSteps.length, next: d.approvalSteps[i + 1], prev, prevByMe: !!prev && prev.decidedBy === ctx.me, withdraw };
    }
    case "APPROVED": {
      // org-02: a scheduled change applies by itself at the time served by its settings and can be moved or cancelled before it;
      // under approval.policy none (decisions #26) whoever may propose it may, under routing only an applier.
      const canTouch = ctx.can("org_change_apply") || (!ctx.routed && ctx.can("org_change_draft"));
      const days = daysBetween(ctx.today, d.effectiveDate);
      return days > 0 || canTouch ? { kind: "scheduled", days, canTouch } : { kind: "awaitApply" };
    }
    case "SETTLING": {
      const open = d.settlementItems.filter((i) => !i.done);
      return { kind: "settle", open, canArchive: ctx.can("org_change_apply") };
    }
    case "REJECTED":
      return ctx.can("org_change_draft") ? { kind: "redraft", step: rejectedAt } : { kind: "rejected", step: rejectedAt };
    case "APPLIED": return { kind: "applied" };
    case "ARCHIVED": return { kind: "archived" };
    case "CANCELLED": return { kind: "cancelled" };
    default: return { kind: "draftReadOnly" };
  }
}

/** Effective-date presets, the immediate value last: the first working day of next month, next Monday, today. */
export function datePresets(today: string): { label: string; date: string }[] {
  const firstOfNext = new Date(Date.UTC(Number(today.slice(0, 4)), Number(today.slice(5, 7)), 1)).toISOString().slice(0, 10);
  const day = new Date(`${today}T00:00:00Z`).getUTCDay();
  return [
    { label: t("orgChange.date.nextMonth"), date: nextWeekday(firstOfNext) ?? firstOfNext },
    { label: t("orgChange.date.nextMonday"), date: addDays(today, ((8 - day) % 7) || 7) },
    { label: t("orgChange.date.today"), date: today },
  ];
}

/**
 * What a submit did, in words. With approval (`approval.policy.org_structure = route`) the `first` step is next; without it
 * (decisions #26, the pilot default) today's change applied at once and a later one is scheduled for its date.
 */
export function submittedText(d: Pick<Detail, "code" | "kind" | "effectiveDate">, title: string, routed: boolean, today: string, first?: { roleKey: string; assignedUserName?: string | null }) {
  if (routed) return t("orgChange.receipt.submitted", { title, code: d.code, role: first ? stepWho(first, first.assignedUserName) : label(APPROVAL_ROLE, "hr") });
  if (d.effectiveDate && d.effectiveDate > today) return t("orgChange.receipt.scheduled", { title, code: d.code, date: fmtDate(d.effectiveDate) });
  return t("orgChange.receipt.applied", { title, code: d.code });
}

/** The draft's submit button and what pressing it does: submit into approval, or (decisions #26) apply now / on its effective date. */
export function submitWords(d: Pick<Detail, "effectiveDate">, routed: boolean, today: string) {
  if (routed) return { consequence: d.effectiveDate < today ? t("orgChange.next.draft.consequence.lapsed", { date: fmtDate(d.effectiveDate) }) : t("orgChange.next.draft.consequence") };
  return {
    consequence: d.effectiveDate && d.effectiveDate > today
      ? t("orgPropose.consequence.directDated", { date: fmtDate(d.effectiveDate) })
      : [t("orgPropose.consequence.direct"), t("orgPropose.consequence.directUndo")].join(" "),
  };
}

/** CommandError's `own` for appointing and ending heads: the server's refusals in this panel's words, else the shared end refusals. */
export const headRefusal = (code: string) => {
  const id = `org.heads.refused.${code}`;
  return isMessageId(id) ? t(id) : ownRefusal(code);
};
