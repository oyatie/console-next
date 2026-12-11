// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { parseDesignatedDates } from "./leave-designated-dates";

type LeaveRosterEntry = components["schemas"]["LeaveRosterEntry"];
type LeavePromotionRequest = components["schemas"]["LeavePromotionRequest"];
type LeaveRefusalRequest = components["schemas"]["LeaveRefusalRequest"];
type PromotionTrack = LeavePromotionRequest["track"];

export type LeaveFilterMode = "all" | "promote";

export type LeaveNoticeDraft = {
  track: PromotionTrack;
  leavePeriodEnd: string;
  designatedInput: string;
};

export type LeaveNoticeDraftMap = Readonly<Record<string, LeaveNoticeDraft>>;

export type LeaveNoticePayload = {
  entry: LeaveRosterEntry;
  branchId: string;
  targetUserId: string;
  draft: LeaveNoticeDraft;
};

export type LeavePromotionPayload = LeaveNoticePayload & { round: 1 | 2 };

export type ScopedNoticeReceipt = { employeeId: string; message: string };

function defaultLeaveNoticeDraft(today: string): LeaveNoticeDraft {
  return {
    track: "annual",
    leavePeriodEnd: `${today.slice(0, 4)}-12-31`,
    designatedInput: "",
  };
}

export function readLeaveNoticeDraft(
  drafts: LeaveNoticeDraftMap,
  employeeId: string | null | undefined,
  today: string,
): LeaveNoticeDraft {
  if (employeeId && Object.hasOwn(drafts, employeeId)) {
    return drafts[employeeId]!;
  }
  return defaultLeaveNoticeDraft(today);
}

export function patchLeaveNoticeDraft(
  drafts: LeaveNoticeDraftMap,
  employeeId: string,
  today: string,
  patch: Partial<LeaveNoticeDraft>,
): LeaveNoticeDraftMap {
  const current = readLeaveNoticeDraft(drafts, employeeId, today);
  return {
    ...drafts,
    [employeeId]: { ...current, ...patch },
  };
}

export function clearLeaveNoticeDraft(
  drafts: LeaveNoticeDraftMap,
  employeeId: string,
): LeaveNoticeDraftMap {
  if (!Object.hasOwn(drafts, employeeId)) return drafts;
  const next: Record<string, LeaveNoticeDraft> = { ...drafts };
  delete next[employeeId];
  return next;
}

export function selectLeaveRoster(
  items: readonly LeaveRosterEntry[],
  filter: LeaveFilterMode,
  search: string,
  selectedId: string | null,
) {
  let promoteCount = 0;
  let totalGrant = 0;
  let totalUsed = 0;
  let totalLeft = 0;
  const trimmed = search.trim().toLowerCase();
  const visible: LeaveRosterEntry[] = [];
  for (const r of items) {
    if (r.tone === "promote") promoteCount += 1;
    totalGrant += r.grant;
    totalUsed += r.used;
    totalLeft += r.left;
    if (filter === "promote" && r.tone !== "promote") continue;
    if (!trimmed || r.name.toLowerCase().includes(trimmed) || (r.team ?? "").toLowerCase().includes(trimmed)) {
      visible.push(r);
    }
  }
  const selected = visible.find((r) => r.employee_id === selectedId) ?? visible[0] ?? null;
  return { promoteCount, totalGrant, totalUsed, totalLeft, visible, selected };
}

export function resolveLeaveTarget<B extends { id: string }>(params: {
  selected: LeaveRosterEntry | null;
  branches: readonly B[];
  matchedPerson?: { id: string; branch_ids?: readonly string[] | null };
  branchOverride: { employeeId: string; branchId: string } | null;
}) {
  const { selected, branches, matchedPerson, branchOverride } = params;
  const targetUserId = selected?.target_user_id ?? matchedPerson?.id ?? "";
  const employeeBranchIds = matchedPerson?.branch_ids?.length
    ? matchedPerson.branch_ids
    : selected?.branch_id
      ? [selected.branch_id]
      : [];
  const assignedBranches = employeeBranchIds.length
    ? branches.filter((wp) => employeeBranchIds.includes(wp.id))
    : [];
  const selectableBranches = assignedBranches.length > 0 ? assignedBranches : branches;
  const effectiveBranchId =
    (selected && branchOverride?.employeeId === selected.employee_id ? branchOverride.branchId : "") ||
    selected?.branch_id ||
    selectableBranches[0]?.id ||
    branches[0]?.id ||
    "";
  return { targetUserId, selectableBranches, effectiveBranchId };
}

export function buildLeavePromotionRequest(payload: LeavePromotionPayload): LeavePromotionRequest {
  return {
    branch_id: payload.branchId,
    target_user_id: payload.targetUserId,
    target_employee_id: payload.entry.employee_id,
    target_name: payload.entry.name,
    round: payload.round,
    track: payload.draft.track,
    leave_period_end: payload.draft.leavePeriodEnd.trim(),
    ...(payload.round === 2 ? { designated_dates: parseDesignatedDates(payload.draft.designatedInput).dates } : {}),
  };
}

export function buildLeaveRefusalRequest(payload: LeaveNoticePayload): LeaveRefusalRequest {
  return {
    branch_id: payload.branchId,
    target_user_id: payload.targetUserId,
    target_employee_id: payload.entry.employee_id,
    target_name: payload.entry.name,
    track: payload.draft.track,
    leave_period_end: payload.draft.leavePeriodEnd.trim(),
  };
}

export function scopedCommandError(
  cmd: { error: unknown; isChecking: boolean; variables?: { entry: { employee_id: string } } },
  selectedEmployeeId: string | null,
): unknown {
  if (!cmd.error) return null;
  return cmd.isChecking || cmd.variables?.entry.employee_id === selectedEmployeeId ? cmd.error : null;
}
