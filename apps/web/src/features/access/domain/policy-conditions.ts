// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";

type PolicyNoCodeBlocks = components["schemas"]["PolicyNoCodeBlocks"];

export type Conditions = NonNullable<PolicyNoCodeBlocks["conditions"]>;
export type Condition = Conditions[number];

export function initial(attr: string): Condition {
  if (attr === "self") return { attr: "owner", op: "eq", value: { kind: "subject_attr", value: "user_id" } };
  if (attr === "legal_hold") return { attr, op: "eq", value: { kind: "bool", value: true } };
  const op = attr === "roles" || attr === "clearance_keys" ? "contains" : "eq";
  return { attr, op, value: { kind: "literal", value: "" } };
}

// A declared object property or a newer operand stays intact when other fields change.
export function editableKind({ attr, op, value }: Condition) {
  if (op === "contains") return (attr === "roles" || attr === "clearance_keys") && value.kind === "literal" ? attr : null;
  if (attr === "owner" && value.kind === "subject_attr" && value.value === "user_id") return "self";
  if (attr === "legal_hold" && value.kind === "bool") return attr;
  return (attr === "owner" || attr === "branch") && value.kind === "literal" ? attr : null;
}

export function incomplete(conditions: Conditions) {
  return conditions.some(c => editableKind(c) && c.value.kind === "literal" && !String(c.value.value).trim());
}
