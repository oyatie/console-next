// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import type { OrderAction } from "./forms";
type Order = components["schemas"]["WorkOrderDetail"];
type Access = {
  user?: string;
  roles: readonly string[];
  can: (feature: string, branch?: string, requestOnly?: boolean) => boolean;
};
export function orderActions(row: Order, access: Access, related: boolean, hasTargets: boolean): OrderAction[] {
  const can = (f: string, request = false) => access.can(f, row.branch_id, request);
  const mine = row.assignments.some((x) => x.mechanic_id === access.user);
  const pending = row.approval_line.find((x) => x.role !== "MECHANIC" && ["REQUESTED", "PENDING"].includes(x.status));
  const review = can("completion_review");
  const open = !["ARCHIVED", "CANCELLED", "FINAL_COMPLETED"].includes(row.status);
  const actions: OrderAction[] = [];
  if (!related) {
    if (open && can("work_order_edit_intake")) actions.push("edit");
    if (open && can("priority_manage")) actions.push("setPriority");
    if (
      ["RECEIVED", "UNASSIGNED", "ON_HOLD", "REVISIT_REQUIRED", "DELAYED"].includes(row.status) &&
      can("assignee_manage")
    )
      actions.push("assign");
    if (
      can("work_order_start") &&
      ((mine &&
        [
          "ASSIGNED",
          "ON_HOLD",
          "PART_WAITING",
          "EQUIPMENT_IN_USE",
          "REVISIT_REQUIRED",
          "DELAYED",
          "TEMPORARY_ACTION",
        ].includes(row.status)) ||
        (!row.assignments.length && ["RECEIVED", "UNASSIGNED"].includes(row.status)))
    )
      actions.push("start");
    if (mine && can("work_report_submit") && row.status === "IN_PROGRESS") actions.push("report");
    if (
      review &&
      ["REPORT_SUBMITTED", "ADMIN_REVIEW"].includes(row.status) &&
      pending?.approver_id === access.user &&
      !!access.user
    )
      actions.push("approve", "approvePasskey");
    if (review && open && row.status !== "REJECTED") actions.push("reject");
    if (open && row.priority === "P1" && can("work_order_create")) actions.push("dispatch");
    return actions;
  }
  if (open && can("target_manage", true)) actions.push("target");
  if (hasTargets && can("target_manage")) actions.push("reviewTarget");
  if (open && can("priority_manage")) actions.push("vendorWork");
  const s = row.settlement;
  if (
    !s &&
    ["REPORT_SUBMITTED", "ADMIN_REVIEW", "FINAL_COMPLETED"].includes(row.status) &&
    (review || (mine && can("work_report_submit")))
  )
    actions.push("newSettlement");
  if (s?.status === "DRAFT" && (review || (s.created_by === access.user && can("work_report_submit"))))
    actions.push("submitSettlement");
  if (s?.status === "SUBMITTED" && review && s.submitted_by !== access.user) actions.push("reviewSettlement");
  if (
    s &&
    ["DRAFT", "SUBMITTED"].includes(s.status) &&
    review &&
    access.roles.some((r) => ["ADMIN", "EXECUTIVE", "SUPER_ADMIN"].includes(r))
  )
    actions.push("voidSettlement");
  return actions;
}
