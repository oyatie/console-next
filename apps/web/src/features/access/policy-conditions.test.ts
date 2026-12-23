// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { parseDraftRecord } from "./api/policy";
import { editableKind, incomplete, initial } from "./domain/policy-conditions";
import { draftActionsState } from "./domain/policy-lifecycle";

const row = { effect: "permit", action: "view", resource_type: "employee" };

test("one unreadable predicate blocks editing the entire draft", () => {
  for (const bad of [
    null, {}, { ...initial("owner"), op: "starts_with" },
    { ...initial("legal_hold"), value: { kind: "bool", value: "false" } },
    { ...initial("self"), value: { kind: "unknown", value: "branch" } },
  ]) {
    expect(parseDraftRecord({ normalized_row: { ...row, conditions: [initial("self"), bad] } }).normalized_row).toBeNull();
  }
  expect(parseDraftRecord({ normalized_row: row }).normalized_row).toBeNull();
  expect(parseDraftRecord({ normalized_row: { ...row, conditions: [] } }).normalized_row?.conditions).toEqual([]);
});

test("round trip exclusions and readonly attributes without rewriting an operand", () => {
  const custom = { attr: "cost_center", op: "ne", value: { kind: "literal", value: "ops" } } as const;
  const conditions = [initial("self"), { ...initial("legal_hold"), op: "ne" }, custom];
  expect(parseDraftRecord({ normalized_row: { ...row, conditions } }).normalized_row?.conditions).toEqual(conditions);
  expect(editableKind(custom)).toBeNull();
  expect(editableKind({ ...initial("owner"), value: { kind: "subject_attr", value: "org" } })).toBeNull();
  for (const attr of ["owner", "branch", "roles", "clearance_keys"]) {
    const condition = initial(attr);
    expect(incomplete([condition])).toBe(true);
    expect(incomplete([{ ...condition, value: { kind: "literal", value: "  " } }])).toBe(true);
    expect(incomplete([{ ...condition, value: { kind: "literal", value: "a" } }])).toBe(false);
  }
  expect(incomplete([initial("legal_hold"), initial("self"), custom])).toBe(false);
});

test("an earlier contributor is blocked even when the last editor is someone else", () => {
  const draft = parseDraftRecord({ created_by: "author", updated_by: "editor", review_status: "review_pending", validation_status: "valid" });
  for (const account of ["author", "editor"]) expect(draftActionsState(draft, account).canReview).toBe(false);
  expect(draftActionsState(draft, "reviewer").canReview).toBe(true);
  const previous = parseDraftRecord({ ...draft, current_user_contributed: true });
  expect(draftActionsState(previous, "earlier")).toMatchObject({ isSelfReview: true, canReview: false });
  const stale = parseDraftRecord({ ...draft, current_user_contributed: false });
  expect(draftActionsState(stale, "editor").canReview).toBe(false);
});
