// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { codeText } from "../../lib/labels";
import { shortMonthDay } from "../../lib/pure/kst-day";
import { REFUSED_BEFORE_WRITE } from "../../lib/react/command";
import { catalogRefusal } from "../../lib/refusal";
import { describeOp } from "../../reference/org/present";
import type { ApprovalDocument, ApprovalItem, ApprovalPage, ApprovalViewer } from "./api";

export const decisionRefusalText = (code: string) =>
  code === "approval_decision_unavailable"
    ? t("approvals.viewer.unavailable")
    : code === "approval_document_changed" ? t("approvals.viewer.changed")
    : code === "step_up_required" || code === "passkey_step_up_required"
      ? t("approvals.bulk.stepUpRequired")
      : code === "passkey_step_up_failed"
        ? t("approvals.viewer.stepUpFailed")
        : code === "approval_head_unresolved"
          ? t("approvals.viewer.headUnresolved")
          : code === "approval_delegation_sod_violation"
            ? t("approvals.viewer.delegationSod")
            : code === "bulk_decision_disabled"
              ? t("approvals.bulk.disabled")
              : code === "leave_period_closed"
                ? t("approvals.leave.periodClosed")
              : code === "leave_no_scheduled_workdays"
                ? t("approvals.leave.noWorkday")
              : REFUSED_BEFORE_WRITE.has(code)
                ? t("approvals.bulk.busy")
              : catalogRefusal(code) ?? codeText(`requestOutcome.code.${code}`, codeText(`common.failed.code.${code}`, t("approvals.viewer.blockedHint")));

/** The words of a failed decision that say more than the code does alone. */
export const decisionErrorText = (code: string) =>
  code === "passkey_step_up_required"
    ? t("approvals.viewer.stepUpRequired")
    : ["approval_document_changed", "passkey_step_up_failed", "approval_head_unresolved", "approval_delegation_sod_violation", "approval_decision_unavailable", "leave_period_closed", "leave_no_scheduled_workdays"].includes(code)
      ? decisionRefusalText(code)
      : undefined;

/** The person closed the passkey prompt: nothing was sent, and nothing is said. */
export const decisionCancelled = (error: unknown) => error instanceof Error && error.message === "passkey_cancelled";

/** The server decides at most this many items in one bulk request and refuses a larger batch whole. */
export const MAX_BULK_APPROVALS = 50;

/**
 * A row joins a bulk approval only when the server can decide it as listed: pending, unblocked, no passkey, a known
 * revision, and for leave the days it takes. Never a payroll run: its row does not show the amounts.
 */
export const bulkEligible = (item: ApprovalItem) =>
  item.box === "pending" && item.source.key !== "payroll" && !item.decision_refusal && !item.step_up_required && item.revision != null &&
  item.leave?.charge_units !== null;

/** The ticked rows, each with the revision it showed when it was ticked: a bulk approval decides that one and no later. */
export type ApprovalTicks = Readonly<Record<string, number | undefined>>;

/** Select all: the first eligible rows, up to the batch limit, so the count shown is the count sent. */
export const bulkSelectAll = (items: readonly ApprovalItem[]): ApprovalTicks =>
  Object.fromEntries(items.filter(bulkEligible).slice(0, MAX_BULK_APPROVALS).map(item => [item.id, item.revision]));

/** The rows bulk approval is released for: leave ships with its own screen, the others with returns and print. */
export const bulkReleased = (items: readonly ApprovalItem[], returns: boolean) =>
  returns ? items : items.filter(item => item.leave);

/** One row on or off; a row past the batch limit stays off. */
export const bulkToggle = (ticks: ApprovalTicks, { id, revision }: Pick<ApprovalItem, "id" | "revision">, on: boolean): ApprovalTicks => {
  const { [id]: _, ...others } = ticks;
  return on && Object.keys(others).length < MAX_BULK_APPROVALS ? { ...others, [id]: revision } : others;
};

const KST_OFFSET_MS = 9 * 60 * 60 * 1000;
const DAY_MS = 24 * 60 * 60 * 1000;

/** Computes whole KST calendar days remaining until `dueAt` (`< 0` overdue, `0` today, `> 0` future). */
export function dueDaysRemaining(dueAt: string | null | undefined, now: Date = new Date()): number | null {
  if (!dueAt) return null;
  const dueMs = Date.parse(dueAt);
  if (!Number.isFinite(dueMs)) return null;
  const dueDay = Math.floor((dueMs + KST_OFFSET_MS) / DAY_MS);
  const nowDay = Math.floor((now.getTime() + KST_OFFSET_MS) / DAY_MS);
  return dueDay - nowDay;
}

/** Derives queue position and prev/next neighbors from a single coherent list query's cached pages. */
export function approvalQueueContextFromPages(pages: readonly ApprovalPage[], approvalId: string) {
  if (pages.length === 0) return null;
  const items = pages.flatMap(page => page.items);
  const idx = items.findIndex(item => item.id === approvalId);
  if (idx < 0) return null;
  const box = items[idx]!.box;
  const hasMore = Boolean(pages.at(-1)?.next_cursor);
  const total = hasMore ? Math.max(items.length, pages[0]?.counts[box] ?? items.length) : items.length;
  return {
    index: idx + 1,
    total,
    prevId: idx > 0 ? items[idx - 1]!.id : undefined,
    nextId: idx + 1 < items.length ? items[idx + 1]!.id : undefined,
  };
}

/** Builds structured before/after diff entries from server-provided proposal operations and unit names. */
export function proposalDiffs(d: Pick<ApprovalDocument, "title" | "proposal" | "proposal_names">) {
  const ops = d.proposal ?? [];
  if (ops.length === 0) return [];
  const name = (unitId?: string | null) => (unitId ? d.proposal_names?.[unitId] : undefined);
  const fallback = (unitId?: string | null) => name(unitId) ?? (unitId ? unitId.slice(0, 8) : "—");
  const names = { unit: name, region: name, branch: name };
  return ops.map((op, index) => {
    switch (op.op) {
      case "RENAME_ORG_UNIT":
        return { id: `op-${index}`, subject: t("orgPropose.diff.chip.renamed"), before: fallback(op.orgUnitId), after: op.name };
      case "MOVE_ORG_UNIT":
        return { id: `op-${index}`, subject: fallback(op.orgUnitId), before: t("orgPropose.diff.now"), after: fallback(op.parentId) };
      case "REASSIGN_ORG_UNIT":
        return {
          id: `op-${index}`,
          subject: op.employeeIds?.length
            ? `${t("home.worklist.impact.transfer")} (${t("home.worklist.personCount", { count: op.employeeIds.length })})`
            : t("home.worklist.impact.transfer"),
          before: fallback(op.fromOrgUnit),
          after: fallback(op.toOrgUnit),
        };
      case "DISSOLVE_ORG_UNIT":
        return {
          id: `op-${index}`,
          subject: fallback(op.orgUnitId),
          before: t("enum.unitStatus.ACTIVE"),
          after: t("orgPropose.diff.chip.dissolved"),
        };
      case "CREATE_ORG_UNIT":
        return { id: `op-${index}`, subject: op.name, after: [t("orgPropose.diff.chip.created"), op.parentId && fallback(op.parentId)].filter(Boolean).join(" · ") };
      default:
        return { id: `op-${index}`, subject: t("approvals.field.proposal"), after: describeOp(op, names) };
    }
  });
}

/** `delegates`: whether to mark a step decided by a delegate, which ships with the returns release. */
export function approvalRouteSteps(d: ApprovalDocument, delegates = false) {
  return d.route.map((step, index) => {
    const delegateNote = delegates && step.acted_as_delegate_for?.name
      ? t("approvals.delegate.for", { name: step.acted_as_delegate_for.name })
      : undefined;
    const who = [step.label, step.assignee, delegateNote].filter(Boolean).join(" · ");
    if (d.decision_refusal && step.state === "current") {
      return {
        key: step.id,
        who,
        state: step.state,
        meta: undefined,
      };
    }
    const stepDate = step.decided_at ? shortMonthDay(step.decided_at) : index === 0 && d.requested_at ? shortMonthDay(d.requested_at) : undefined;
    const defaultMeta =
      step.state === "done"
        ? stepDate
          ? `${t("home.inbox.tab.done")} ${stepDate}`
          : t("home.inbox.tab.done")
        : step.state === "current"
          ? t("orgChange.chain.current")
          : step.state === "failed"
            ? step.decision === "RETURNED"
              ? t("approvals.status.returned")
              : t("home.inbox.outcome.REJECTED")
            : t(d.status.key === "CANCELLED" ? "requestOutcome.CANCELLED" : "orgChange.settle.waiting");
    return {
      key: step.id,
      who,
      state: step.state,
      meta: step.meta ?? defaultMeta,
    };
  });
}

type ApprovalRelatedLink =
  | { key: string; kind: string; label: string; to: "/people"; search: { unit: string } }
  | { key: string; kind: string; label: string; to: "/org"; search: { sel: string } }
  | { key: string; kind: string; label: string; to: "/org/changes/$id"; params: { id: string } }
  | { key: string; kind: string; label: string; to: "/payroll/runs/$id"; params: { id: string } }
  | { key: string; kind: string; label: string; to: "/people/$id"; params: { id: string }; search: Record<string, never> }
  | { key: string; kind: string; label: string; to: "/people/exits/$id"; params: { id: string }; search: Record<string, never> }
  | { key: string; kind: string; label: string; to: "/audit/support-access"; search: { review: string } }
  | { key: string; kind: string; label: string; to: "/requests/$id"; params: { id: string } }
  | { key: string; kind: string; label: string; to: "/people/period-locks"; search: { review: string } }
  | { key: string; kind: string; label: string; to: "/statutory"; search: { event: string } }
  | { key: string; kind: string; label: string; to: "/account" };

function viewerRelatedLink(viewer: ApprovalViewer, kindLabel: string): ApprovalRelatedLink {
  const label = t("approvals.openSource");
  if (viewer.kind === "org_change") return { key: `viewer-${viewer.id}`, kind: kindLabel, label, to: "/org/changes/$id", params: { id: viewer.id } };
  if (viewer.kind === "payroll_run") return { key: `viewer-${viewer.id}`, kind: kindLabel, label, to: "/payroll/runs/$id", params: { id: viewer.id } };
  if (viewer.kind === "employee") return { key: `viewer-${viewer.id}`, kind: kindLabel, label, to: "/people/$id", params: { id: viewer.id }, search: {} };
  if (viewer.kind === "exit_case") return { key: `viewer-${viewer.id}`, kind: kindLabel, label, to: "/people/exits/$id", params: { id: viewer.id }, search: {} };
  if (viewer.kind === "support_session") return { key: `viewer-${viewer.id}`, kind: kindLabel, label, to: "/audit/support-access", search: { review: viewer.id } };
  if (viewer.kind === "change_request") return { key: `viewer-${viewer.id}`, kind: kindLabel, label, to: "/requests/$id", params: { id: viewer.id } };
  if (viewer.kind === "period_lock") return { key: `viewer-${viewer.id}`, kind: kindLabel, label, to: "/people/period-locks", search: { review: viewer.id } };
  if (viewer.kind === "statutory") return { key: `viewer-${viewer.id}`, kind: kindLabel, label, to: "/statutory", search: { event: viewer.id } };
  return { key: "viewer-account", kind: kindLabel, label, to: "/account" };
}

/** Derives pre-decision reference links strictly from server-provided viewer and proposal unit references. */
export function relatedApprovalLinks(d: Pick<ApprovalDocument, "source" | "viewer" | "proposal" | "proposal_names">): ApprovalRelatedLink[] {
  const links: ApprovalRelatedLink[] = [];
  const dissolved = new Set<string>();
  const rosterAdded = new Set<string>();
  for (const op of d.proposal ?? []) {
    if (op.op === "DISSOLVE_ORG_UNIT") dissolved.add(op.orgUnitId);
    if (op.op === "REASSIGN_ORG_UNIT" && !rosterAdded.has(op.fromOrgUnit)) {
      const unitName = d.proposal_names?.[op.fromOrgUnit];
      if (unitName) {
        rosterAdded.add(op.fromOrgUnit);
        links.push({
          key: `roster-${op.fromOrgUnit}`,
          kind: t("approvals.related.roster"),
          label: unitName,
          to: "/people",
          search: { unit: op.fromOrgUnit },
        });
      }
    }
  }
  for (const [unitId, unitName] of Object.entries(d.proposal_names ?? {})) {
    links.push({
      key: `org-${unitId}`,
      kind: t("approvals.related.org"),
      label: dissolved.has(unitId) ? `${unitName} (${t("orgPropose.diff.chip.dissolved")})` : unitName,
      to: "/org",
      search: { sel: unitId },
    });
  }
  if (d.viewer) {
    links.push(viewerRelatedLink(d.viewer, d.source.label));
  }
  return links;
}

/** Where the question for another day stands, while the request waits. */
export const otherDaysState = ({ other_days }: NonNullable<ApprovalDocument["leave"]>) =>
  other_days ? t(other_days.kept ? "approvals.leave.otherDaysKept" : "approvals.leave.otherDaysAsked") : undefined;
