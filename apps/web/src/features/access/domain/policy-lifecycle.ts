// SPDX-License-Identifier: LicenseRef-Proprietary
import type { PolicyDraftRecord } from "../api/policy";

export type PolicyChipTone = "ok" | "info" | "warn" | "danger" | "neutral";

export function policyStatusTone(status: string): PolicyChipTone {
  switch (status) {
    case "enforced":
    case "approved_for_promotion":
    case "valid":
      return "ok";
    case "shadow":
    case "review_pending":
      return "info";
    case "retired":
      return "warn";
    case "rejected":
    case "invalid":
      return "danger";
    default:
      return "neutral";
  }
}

export const DRAFT_LIFECYCLE_STEPS = ["draft", "validated", "review", "approved"] as const;
export type DraftLifecycleStep = (typeof DRAFT_LIFECYCLE_STEPS)[number];

export type DraftLifecycleRailState = {
  steps: readonly DraftLifecycleStep[];
  current: DraftLifecycleStep;
  failed: boolean;
};

export function draftLifecycleRail(
  draft: Pick<PolicyDraftRecord, "validation_status" | "review_status">,
): DraftLifecycleRailState {
  if (draft.review_status === "approved_for_promotion") {
    return { steps: DRAFT_LIFECYCLE_STEPS, current: "approved", failed: false };
  }
  if (draft.review_status === "review_pending") {
    return { steps: DRAFT_LIFECYCLE_STEPS, current: "review", failed: false };
  }
  if (draft.review_status === "rejected") {
    return { steps: DRAFT_LIFECYCLE_STEPS, current: "review", failed: true };
  }
  if (draft.validation_status === "valid") {
    return { steps: DRAFT_LIFECYCLE_STEPS, current: "validated", failed: false };
  }
  if (draft.validation_status === "invalid") {
    return { steps: DRAFT_LIFECYCLE_STEPS, current: "validated", failed: true };
  }
  return { steps: DRAFT_LIFECYCLE_STEPS, current: "draft", failed: false };
}

export type DraftActionGuards = {
  canSubmit: boolean;
  isSelfReview: boolean;
  canReview: boolean;
  canReopen: boolean;
};

export function draftActionsState(
  draft: Pick<PolicyDraftRecord, "validation_status" | "review_status" | "created_by"> | undefined,
  currentUserId: string | undefined,
): DraftActionGuards {
  if (!draft) {
    return { canSubmit: false, isSelfReview: false, canReview: false, canReopen: false };
  }
  const isSelfReview = Boolean(currentUserId && draft.created_by && draft.created_by === currentUserId);
  const canSubmit = draft.validation_status === "valid"
    && (draft.review_status === "draft" || draft.review_status === "rejected");
  const canReview = draft.review_status === "review_pending" && !isSelfReview;
  const canReopen = draft.review_status === "review_pending"
    || draft.review_status === "rejected"
    || draft.review_status === "approved_for_promotion";
  return { canSubmit, isSelfReview, canReview, canReopen };
}
