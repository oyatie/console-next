// SPDX-License-Identifier: LicenseRef-Proprietary
export const priorities = ["P1", "P2", "P3", "OUTSOURCE", "UNSET"] as const;
export const types = ["EMERGENCY", "CORRECTIVE", "PREVENTIVE", "INSPECTION"] as const;
export const causes = ["BREAKDOWN", "RETURN_PREP", "SCHEDULED", "INSPECTION_FINDING", "OTHER"] as const;
export const results = ["COMPLETED", "TEMPORARY_ACTION", "INCOMPLETE", "REVISIT_REQUIRED"] as const;
export const costs = ["LABOR", "PART", "OUTSOURCE", "OTHER"] as const;
export const statuses = [
  "RECEIVED",
  "UNASSIGNED",
  "ASSIGNED",
  "IN_PROGRESS",
  "REPORT_SUBMITTED",
  "ADMIN_REVIEW",
  "FINAL_COMPLETED",
  "REJECTED",
  "ON_HOLD",
  "DELAYED",
  "TEMPORARY_ACTION",
  "PART_WAITING",
  "EQUIPMENT_IN_USE",
  "REVISIT_REQUIRED",
  "ARCHIVED",
  "CANCELLED",
] as const;
export type OrderAction =
  | "create"
  | "edit"
  | "setPriority"
  | "assign"
  | "start"
  | "report"
  | "approve"
  | "approvePasskey"
  | "reject"
  | "target"
  | "reviewTarget"
  | "vendorWork"
  | "dispatch"
  | "newSettlement"
  | "submitSettlement"
  | "reviewSettlement"
  | "voidSettlement";
export type PlanAction = "newPlan" | "sendPlan" | "reviewPlan" | "confirmPlan";
export type Command = OrderAction | PlanAction;
export type Values = Record<string, string>;
export type Line = { kind: (typeof costs)[number]; label: string; amount: string; reference: string };
export type Task = { id: string; description: string; label: string };
export type Person = { id: string; label: string };
export const val = (d: Values, k: string) => d[k]?.trim() ?? "";
export function choice<T extends string>(d: Values, k: string, allowed: readonly T[]): T {
  return allowed.find((x) => x === val(d, k)) ?? allowed[0]!;
}
export const instant = (local: string) => new Date(local + "+09:00").toISOString();
export const positiveMoney = (s: string) => /^\d+$/.test(s) && Number.isSafeInteger(Number(s));

export const emptyLine = (): Line => ({ kind: "LABOR", label: "", amount: "", reference: "" });
