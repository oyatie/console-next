// SPDX-License-Identifier: LicenseRef-Proprietary

type PolicyChipTone = "ok" | "info" | "warn" | "danger" | "neutral";

type PolicyDraftLifecycleInput = {
  validation_status: string;
  review_status: string;
};

type PolicyDraftGuardInput = PolicyDraftLifecycleInput & {
  created_by: string;
  updated_by?: string;
  current_user_contributed?: boolean;
};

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

const DRAFT_LIFECYCLE_STEPS = ["draft", "validated", "review", "approved"] as const;
export type DraftLifecycleStep = (typeof DRAFT_LIFECYCLE_STEPS)[number];

type DraftLifecycleRailState = {
  steps: readonly DraftLifecycleStep[];
  current: DraftLifecycleStep;
  failed: boolean;
};

export function draftLifecycleRail(
  draft: PolicyDraftLifecycleInput,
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

type DraftActionGuards = {
  canSubmit: boolean;
  isSelfReview: boolean;
  canReview: boolean;
  canReopen: boolean;
};

export function draftActionsState(
  draft: PolicyDraftGuardInput | undefined,
  currentUserId: string | undefined,
): DraftActionGuards {
  if (!draft) {
    return { canSubmit: false, isSelfReview: false, canReview: false, canReopen: false };
  }
  const isSelfReview = draft.current_user_contributed === true
    || Boolean(currentUserId && (draft.created_by === currentUserId || draft.updated_by === currentUserId));
  const canSubmit = draft.validation_status === "valid"
    && (draft.review_status === "draft" || draft.review_status === "rejected");
  const canReview = draft.review_status === "review_pending" && !isSelfReview;
  const canReopen = draft.review_status === "review_pending"
    || draft.review_status === "rejected"
    || draft.review_status === "approved_for_promotion";
  return { canSubmit, isSelfReview, canReview, canReopen };
}
