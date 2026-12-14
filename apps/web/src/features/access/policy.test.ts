// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog } from "@console/i18n";
import { parseCatalogEntry, parseDraftRecord, parseSimulationOutcome } from "./api/policy";
import { draftActionsState, draftLifecycleRail, policyStatusTone } from "./domain/policy-lifecycle";

beforeAll(() => loadCatalog("en"));

test("parseDraftRecord binds real backend wire fields including review_status and normalized_row", () => {
  const record = parseDraftRecord({
    id: "00000000-0000-4000-8000-000000000001",
    draft_key: "hr.self_read",
    title: "Employee self profile read",
    normalized_row: {
      effect: "forbid",
      action: "edit",
      resource_type: "payroll_run",
      conditions: [{ attr: "legal_hold", op: "eq", value: { kind: "bool", value: true } }],
    },
    generated_policy_text: 'forbid(principal, action == Action::"edit", resource);',
    validation_status: "invalid",
    validation_errors: ["undeclared resource attribute"],
    review_status: "review_pending",
    reviewer_id: null,
    created_by: "00000000-0000-4000-8000-000000000002",
    created_at: "2026-10-01T00:00:00Z",
    updated_at: "2026-10-02T00:00:00Z",
  });

  expect(record.review_status).toBe("review_pending");
  expect(record.normalized_row).toEqual({
    effect: "forbid",
    action: "edit",
    resource_type: "payroll_run",
    conditions: [{ attr: "legal_hold", op: "eq", value: { kind: "bool", value: true } }],
  });
  expect(record.generated_policy_text).toBe('forbid(principal, action == Action::"edit", resource);');
  expect(record.validation_errors).toEqual(["undeclared resource attribute"]);
});

test("parseCatalogEntry reads stable_key, source, and validation_status", () => {
  const entry = parseCatalogEntry({
    id: "00000000-0000-4000-8000-000000000010",
    stable_key: "pol.hr_baseline",
    title: "Default HR baseline",
    effect: "permit",
    status: "enforced",
    source: "seed",
    validation_status: "valid",
    updated_at: "2026-10-02T00:00:00Z",
  });

  expect(entry).toEqual({
    id: "00000000-0000-4000-8000-000000000010",
    stable_key: "pol.hr_baseline",
    title: "Default HR baseline",
    effect: "permit",
    status: "enforced",
    source: "seed",
    validation_status: "valid",
    updated_at: "2026-10-02T00:00:00Z",
  });
});

test("parseSimulationOutcome fails closed to deny on missing or malformed payloads", () => {
  expect(parseSimulationOutcome(null)).toEqual({
    effect: "deny",
    determining_policies: [],
    errors: [],
    reason: "",
  });
  expect(
    parseSimulationOutcome({
      effect: "allow",
      determining_policies: ["pol-1"],
      errors: [],
      reason: "matched",
    }),
  ).toEqual({
    effect: "allow",
    determining_policies: ["pol-1"],
    errors: [],
    reason: "matched",
  });
});

test("draftLifecycleRail tracks validate, review, promote, and failure states", () => {
  expect(draftLifecycleRail({ validation_status: "invalid", review_status: "draft" })).toMatchObject({
    current: "validated",
    failed: true,
  });
  expect(draftLifecycleRail({ validation_status: "valid", review_status: "draft" })).toMatchObject({
    current: "validated",
    failed: false,
  });
  expect(draftLifecycleRail({ validation_status: "valid", review_status: "review_pending" })).toMatchObject({
    current: "review",
    failed: false,
  });
  expect(draftLifecycleRail({ validation_status: "valid", review_status: "rejected" })).toMatchObject({
    current: "review",
    failed: true,
  });
  expect(draftLifecycleRail({ validation_status: "valid", review_status: "approved_for_promotion" })).toMatchObject({
    current: "approved",
    failed: false,
  });
});

test("draftActionsState gates submission on validation and enforces four-eyes self-review separation", () => {
  const author = "00000000-0000-4000-8000-000000000010";
  const reviewer = "00000000-0000-4000-8000-000000000020";

  expect(draftActionsState({ validation_status: "invalid", review_status: "draft", created_by: author }, author)).toEqual({
    canSubmit: false,
    isSelfReview: true,
    canReview: false,
    canReopen: false,
  });

  expect(draftActionsState({ validation_status: "valid", review_status: "draft", created_by: author }, author)).toEqual({
    canSubmit: true,
    isSelfReview: true,
    canReview: false,
    canReopen: false,
  });

  // Author cannot approve/reject their own review_pending draft, but can reopen (rollback) to draft.
  expect(draftActionsState({ validation_status: "valid", review_status: "review_pending", created_by: author }, author)).toEqual({
    canSubmit: false,
    isSelfReview: true,
    canReview: false,
    canReopen: true,
  });

  // Independent reviewer can approve or reject.
  expect(draftActionsState({ validation_status: "valid", review_status: "review_pending", created_by: author }, reviewer)).toEqual({
    canSubmit: false,
    isSelfReview: false,
    canReview: true,
    canReopen: true,
  });

  expect(policyStatusTone("enforced")).toBe("ok");
  expect(policyStatusTone("shadow")).toBe("info");
  expect(policyStatusTone("retired")).toBe("warn");
  expect(policyStatusTone("rejected")).toBe("danger");
});
