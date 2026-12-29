// SPDX-License-Identifier: LicenseRef-Proprietary
import { kstDayIso, shortMonthDay } from "../../../lib/pure/kst-day";
import type { AttentionInboxItem } from "./inbox-filter";
import { peopleReviewSearch } from "./people-review";

export { kstDayIso, shortMonthDay };

type InlineDecisionClass =
  | "approval"
  | "effectuate"
  | "unlock_ack"
  | "binding_review"
  | "sole_holder_review"
  | "access_move"
  | "passkey";

type ClassRule = {
  readonly id: InlineDecisionClass;
  readonly matches: (item: AttentionInboxItem) => boolean;
};

/** The link that names a decision taken alone, by the kind of review that carries one. */
const SOLE_HOLDER_LINKS: Record<string, string> = { bank_account_sole_holder_review: "bank_account_confirm", leave_sole_holder_review: "leave_sole_holder" };
export const soleHolderLink = (item: AttentionInboxItem) => item.links?.find(link => link.kind === SOLE_HOLDER_LINKS[item.kind]);

/**
 * Explicit registry of inbox item classes that expose an authorized inline command on the worklist row.
 * Every entry requires both the server-emitted command/context fact and its registered canonical link kind.
 */
const INLINE_DECIDABLE_CLASSES: readonly ClassRule[] = [
  {
    id: "approval",
    matches: item =>
      item.can_decide !== false &&
      ((item.links?.[0]?.kind === "org_change" && item.context?.command === "approve") ||
        (item.kind === "approval" && item.links?.[0]?.kind === "approval_run")),
  },
  {
    id: "effectuate",
    matches: item =>
      item.links?.[0]?.kind === "org_change" && item.context?.command === "effectuate",
  },
  {
    id: "unlock_ack",
    matches: item =>
      item.links?.[0]?.kind === "period_lock" && Boolean(item.context?.unlock?.exceptionId),
  },
  {
    id: "binding_review",
    matches: item =>
      item.kind === "account_binding_review" && Boolean(item.context?.command_id),
  },
  {
    id: "sole_holder_review",
    matches: item => (item.kind === "payroll_sole_holder_review" && item.links?.[0]?.kind === "pay_run")
      || Boolean(soleHolderLink(item)),
  },
  {
    id: "access_move",
    matches: item => item.kind === "access_move" && item.links?.[0]?.kind === "access_move",
  },
  {
    id: "passkey",
    matches: item => item.kind === "account_security" && item.links?.[0]?.kind === "account",
  },
];

export function inlineDecisionClass(item: AttentionInboxItem): InlineDecisionClass | null {
  for (const entry of INLINE_DECIDABLE_CLASSES) {
    if (entry.matches(item)) return entry.id;
  }
  return null;
}

export function isInlineApprovalDecidable(item: AttentionInboxItem): boolean {
  return inlineDecisionClass(item) === "approval";
}

export function isStatutoryDeadline(item: AttentionInboxItem): boolean {
  return item.due_basis === "statutory";
}

/** The row's title is a person or a department, so the task is named by its kind, or by the setting somebody planned to change. */
const TITLE_IS_SUBJECT = new Set(["unplaced", "register_review", "identity_review", "access_move", "ops_handover", "login_code_failed", "lost_phone", "former_job_roles", "setting_planned"]);

/** How many people one row stands for, when it stands for more than the person its title names. */
export function groupedPeople(item: AttentionInboxItem): number | undefined {
  return item.links?.[0]?.kind === "people_review" ? item.context?.review_count : undefined;
}

/** True when `item.title` carries the specific task/subject lead rather than a generic ref or structured label. */
export function hasDistinctTaskLead(item: AttentionInboxItem): boolean {
  const title = item.title?.trim();
  if (!title || title === item.ref) return false;
  // An account-security row's title is the account's own name, not its task.
  if (TITLE_IS_SUBJECT.has(item.kind) || item.kind === "privacy_request" || item.kind === "account_security" || item.context?.leave || item.context?.unlock || item.context?.request) return false;
  return true;
}

const DAY_MS = 24 * 60 * 60 * 1000;

function addDaysIso(dayIso: string, delta: number): string {
  const [y, m, d] = dayIso.split("-").map(Number);
  const next = new Date(Date.UTC(y!, m! - 1, d!) + delta * DAY_MS);
  const ny = next.getUTCFullYear();
  const nm = String(next.getUTCMonth() + 1).padStart(2, "0");
  const nd = String(next.getUTCDate()).padStart(2, "0");
  return `${ny}-${nm}-${nd}`;
}

type ScheduleDayColumn = {
  date: string;
  dayLabel: string;
  bucket: "over" | "today" | "upcoming";
};

export function buildScheduleWindow(
  items: readonly AttentionInboxItem[],
  asOf?: string | null,
): {
  monthNumber: number;
  rangeLabel: string;
  days: ScheduleDayColumn[];
} {
  const anchor = kstDayIso(asOf) ?? "2026-11-10";
  const dated = items
    .map(item => kstDayIso(item.due))
    .filter((d): d is string => d !== null)
    .sort();

  let start = addDaysIso(anchor, -3);
  let end = addDaysIso(anchor, 14);
  const minStart = addDaysIso(anchor, -10);
  if (dated.length > 0) {
    if (dated[0]! < start) {
      start = dated[0]! < minStart ? minStart : dated[0]!;
    }
    if (dated[dated.length - 1]! > end) end = dated[dated.length - 1]!;
  }
  const maxEnd = addDaysIso(start, 27);
  if (end > maxEnd) end = maxEnd;

  const days: ScheduleDayColumn[] = [];
  let cursor = start;
  while (cursor <= end && days.length < 28) {
    days.push({
      date: cursor,
      dayLabel: cursor.slice(8, 10),
      bucket: cursor < anchor ? "over" : cursor === anchor ? "today" : "upcoming",
    });
    cursor = addDaysIso(cursor, 1);
  }

  const monthNumber = Number(anchor.slice(5, 7));
  const rangeLabel = `${start.slice(5)} ~ ${days[days.length - 1]!.date.slice(5)}`;
  return { monthNumber, rangeLabel, days };
}

export type OptionalWorklistColumn = "date" | "reason" | "statutory" | "action";
export const ALL_OPTIONAL_WORKLIST_COLUMNS: readonly OptionalWorklistColumn[] = [
  "date",
  "reason",
  "statutory",
  "action",
];

export type WorklistSortField = "due" | "task";

export function sortWorklistItems(
  items: readonly AttentionInboxItem[],
  field: WorklistSortField,
  direction: "asc" | "desc",
  taskLabel?: (item: AttentionInboxItem) => string,
): AttentionInboxItem[] {
  const sign = direction === "asc" ? 1 : -1;
  return [...items].sort((a, b) => {
    if (field === "task") {
      const la = (taskLabel ? taskLabel(a) : a.title) ?? "";
      const lb = (taskLabel ? taskLabel(b) : b.title) ?? "";
      const byTask = la.localeCompare(lb, "ko");
      return sign * (byTask !== 0 || !taskLabel ? byTask : (a.title ?? "").localeCompare(b.title ?? "", "ko"));
    }
    const da = a.due ? Date.parse(a.due) : Number.NaN;
    const db = b.due ? Date.parse(b.due) : Number.NaN;
    const aValid = !Number.isNaN(da);
    const bValid = !Number.isNaN(db);
    if (!aValid && !bValid) return 0;
    if (!aValid) return 1;
    if (!bValid) return -1;
    return sign * (da - db);
  });
}

/** Canonical workspace-tab href for a worklist item's primary link. */
export function worklistItemHref(item: AttentionInboxItem): string | null {
  const link = item.links?.[0];
  if (!link) return null;
  const review = peopleReviewSearch(link.id);
  switch (link.kind) {
    case "org_change":
      return `/org/changes/${encodeURIComponent(link.id)}`;
    case "approval_run":
      return `/approvals/${encodeURIComponent(link.id)}`;
    case "people_review":
      return review && `/people?review=${review.review}${review.status ? `&status=${review.status}` : ""}`;
    case "employee":
      return `/people/${encodeURIComponent(link.id)}${item.kind === "lost_phone" ? "?tab=access" : ""}`;
    case "user":
      return `/people?view=accounts&sel=${encodeURIComponent(link.id)}`;
    case "account_access":
      return `/access/people/${encodeURIComponent(link.id)}`;
    case "privacy_request":
      return `/account/privacy/intake/${encodeURIComponent(link.id)}`;
    case "change_request":
      return `/people/requests?sel=${encodeURIComponent(link.id)}`;
    case "exit_case":
      return `/people/exits/${encodeURIComponent(link.id)}`;
    case "period_lock":
      return `/people/period-locks?review=${encodeURIComponent(link.id)}`;
    case "pay_run":
      return `/payroll/runs/${encodeURIComponent(link.id)}`;
    case "statutory":
      return `/statutory?event=${encodeURIComponent(link.id)}`;
    case "support_session":
      return `/audit/support-access?review=${encodeURIComponent(link.id)}`;
    case "identifier_correction":
      return `/org/entities?correction=${encodeURIComponent(link.id)}#identifier-corrections`;
    case "registration_check": {
      const [entityId, regId] = link.id.split("/");
      return entityId && regId
        ? `/org/entities/${encodeURIComponent(entityId)}?nts=${encodeURIComponent(regId)}`
        : null;
    }
    case "my_leave":
      return "/leave";
    case "account":
      return "/account";
    default:
      return null;
  }
}
