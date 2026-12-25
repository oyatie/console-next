// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api";
import { AT, id, LONG_NAME, user } from "./fixtures";
import { recordStatuses, type OrgChangeState } from "../states/registry";

type S = components["schemas"];
export function orgChanges(count: number, long = false): S["OrgChangeSummary"][] {
  const statuses = ["DRAFT", "APPROVED", "APPLIED"] as const;
  const dates = ["2026-11-01", "2026-11-02", "2026-11-03"] as const;
  return Array.from({ length: count }, (_, i) => ({
    id: id(3000 + i), code: `OC-2026-${String(i + 1).padStart(4, "0")}`, kind: "NEW", status: statuses[i % statuses.length]!,
    target: { kind: "ORG_UNIT", ref: id(5000 + i), label: long ? LONG_NAME.repeat(3) : `검증부서 ${i + 1}` },
    effectiveDate: dates[i % dates.length]!, reason: long ? LONG_NAME.repeat(8) : "조직 운영 개선",
    headcount: 3, siteCount: 1, teamCount: 1, draftedBy: i % 2 === 0 ? user.id : id(5), draftedByName: long ? LONG_NAME : i % 2 === 0 ? user.display_name : "김기안",
    createdAt: AT, updatedAt: AT,
  }));
}

export function orgChange(state: OrgChangeState): Omit<S["OrgChangeDetail"], "status"> & { status: (typeof recordStatuses)[keyof typeof recordStatuses] | "APPLIED" } {
  const summary = orgChanges(1, state === "long")[0]!;
  const status = Object.entries(recordStatuses).find(([key]) => key === state)?.[1] ?? "APPLIED";
  const approval = status === "IN_APPROVAL" || status === "REJECTED";
  const entries = state === "large" ? 2000 : 3;
  return {
    ...summary, status,
    proposal: [{ op: "CREATE_ORG_UNIT", kind: "DEPARTMENT", parentId: null, name: summary.target.label }],
    preflight: { computedAt: AT, stale: false, blockers: [], warnings: [], headcount: 3, dependentsTotal: 0, passed: ["CHANGE_REHEARSED"], receipt: "read" },
    approvalSteps: approval ? [{ id: id(6000), stepOrder: 1, roleKey: "hr", decision: status === "REJECTED" ? "REJECTED" : "PENDING", decidedByName: status === "REJECTED" ? "김검토" : null, memo: status === "REJECTED" ? "시행일을 다시 검토해 주십시오" : undefined }] : [],
    settlementItems: status === "SETTLING" ? [{ id: id(6001), itemKey: "POSITIONS", label: "직책 정리", done: false, doneByName: null }] : [],
    // One a day, the newest last: the same act again on one day is one line of the history.
    events: Array.from({ length: entries }, (_, i) => ({
      at: new Date(Date.parse(AT) - (entries - 1 - i) * 86_400_000).toISOString(), actor: user.id, actorName: summary.draftedByName, action: "draft.update",
    })),
  };
}
