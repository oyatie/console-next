// SPDX-License-Identifier: LicenseRef-Proprietary
import { types, causes, priorities, results, type Command } from "./forms";
type Name =
  | "symptom"
  | "request"
  | "classification"
  | "cause"
  | "priority"
  | "due"
  | "diagnosis"
  | "actionTaken"
  | "result"
  | "comment"
  | "reason"
  | "decision"
  | "vendor"
  | "contact"
  | "note"
  | "planDate"
  | "latitude"
  | "longitude";
type F = { key: Name; options?: readonly string[]; optional?: boolean; type?: "date" | "datetime-local" | "number" };
export function fields(k: Command): F[] {
  switch (k) {
    case "create":
    case "edit":
      return [
        { key: "symptom" },
        { key: "request", optional: true },
        { key: "classification", optional: k === "edit", options: types },
        { key: "cause", optional: k === "edit", options: causes },
        ...(k === "create" ? [{ key: "due" as const, optional: true, type: "datetime-local" as const }] : []),
      ];
    case "setPriority":
      return [{ key: "priority", options: priorities }];
    case "report":
      return [{ key: "result", options: results }, { key: "diagnosis" }, { key: "actionTaken" }];
    case "approve":
    case "approvePasskey":
      return [{ key: "comment" }];
    case "reject":
    case "voidSettlement":
      return [{ key: "reason" }];
    case "target":
      return [{ key: "due", type: "datetime-local" }, { key: "reason" }];
    case "reviewTarget":
    case "reviewPlan":
      return [
        { key: "decision", options: ["APPROVED", "REJECTED"] },
        { key: "comment", optional: true },
      ];
    case "reviewSettlement":
      return [
        { key: "decision", options: ["APPROVED", "RETURNED"] },
        { key: "comment", optional: true },
      ];
    case "vendorWork":
      return [{ key: "vendor" }, { key: "contact", optional: true }, { key: "reason" }];
    case "newSettlement":
      return [{ key: "note", optional: true }];
    case "newPlan":
      return [{ key: "planDate", type: "date" }];
    case "dispatch":
      return [
        { key: "latitude", optional: true, type: "number" },
        { key: "longitude", optional: true, type: "number" },
      ];
    default:
      return [];
  }
}
