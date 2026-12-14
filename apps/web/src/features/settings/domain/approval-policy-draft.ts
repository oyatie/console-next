// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";

type Schemas = components["schemas"];
type ApprovalPolicy = Schemas["ApprovalPolicy"];

/** A step as edited: the server's values, kept as given even where this client does not know them. */
type ApprovalPolicyStepInput = Omit<Schemas["ApprovalPolicyStep"], "id">;

export type SaveApprovalPolicyRequest = Omit<Schemas["SaveApprovalPolicyRequest"], "due_mode" | "steps"> & {
  due_mode: string;
  steps: ApprovalPolicyStepInput[];
};

/** A route step as the editor holds it: the server's values and a key for the row. */
export type DraftStep = ApprovalPolicyStepInput & { localId: string };

export type PolicyDraft = {
  due_mode: string;
  default_step_business_days: number;
  allow_return: boolean;
  allow_delegation: boolean;
  steps: DraftStep[];
  /** The version the draft was opened from (0: none saved); a save over a later one is refused. */
  base: number;
};

/** A policy as its editor opens it, or the built-in starting point when none is saved. */
export function policyDraft(policy: ApprovalPolicy | undefined): PolicyDraft {
  if (!policy) {
    return { due_mode: "BUSINESS_DAYS", default_step_business_days: 3, allow_return: true, allow_delegation: true, steps: [], base: 0 };
  }
  return {
    base: policy.version,
    due_mode: policy.due_mode,
    default_step_business_days: policy.default_step_business_days,
    allow_return: policy.allow_return,
    allow_delegation: policy.allow_delegation,
    steps: policy.steps.map((step) => ({
      localId: step.id,
      step_order: step.step_order,
      step_kind: step.step_kind,
      resolver_kind: step.resolver_kind,
      role_key: step.role_key,
      user_id: step.user_id,
      business_days_override: step.business_days_override,
      allow_acting_head: step.allow_acting_head,
      co_head_rule: step.co_head_rule,
    })),
  };
}

export function reindexSteps(steps: DraftStep[]): DraftStep[] {
  return steps.map((step, idx) => ({ ...step, step_order: idx + 1 }));
}

export function policySaveBody(draft: PolicyDraft): SaveApprovalPolicyRequest {
  return {
    due_mode: draft.due_mode,
    default_step_business_days: draft.default_step_business_days,
    allow_return: draft.allow_return,
    allow_delegation: draft.allow_delegation,
    steps: reindexSteps(draft.steps).map(({ localId: _id, ...step }) => ({
      ...step,
      role_key: step.resolver_kind === "GRANT_HOLDER" ? (step.role_key?.trim() || null) : null,
      user_id: step.resolver_kind === "NAMED_USER" ? (step.user_id?.trim() || null) : null,
    })),
    expected_version: draft.base,
  };
}
