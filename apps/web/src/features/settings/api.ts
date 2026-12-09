// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, ApiError, unwrap } from "@console/api";
import { get } from "../../lib/query";

export const APPROVAL_DOC_CLASSES = [
  "org_structure",
  "payroll_run",
  "leave",
  "attendance_close",
  "people_correction",
  "exit",
  "appointment",
  "general",
] as const;

export type ApprovalDocClass = (typeof APPROVAL_DOC_CLASSES)[number];
export type ApprovalDueMode = "LEGAL_DEADLINE" | "BUSINESS_DAYS";
export type ApprovalStepKind = "APPROVE" | "AGREE" | "REFERENCE";
export type ApprovalResolverKind =
  | "ORG_UNIT_HEAD"
  | "PARENT_UNIT_HEAD"
  | "WORKPLACE_HEAD"
  | "ROLE"
  | "NAMED_USER";
export type CoHeadRule = "ANY" | "ALL";

export type ApprovalPolicyStep = {
  id: string;
  step_order: number;
  step_kind: ApprovalStepKind;
  resolver_kind: ApprovalResolverKind;
  role_key: string | null;
  user_id: string | null;
  business_days_override: number | null;
  allow_acting_head: boolean;
  co_head_rule: CoHeadRule;
};

export type ApprovalPolicyStepInput = {
  step_order: number;
  step_kind: ApprovalStepKind;
  resolver_kind: ApprovalResolverKind;
  role_key: string | null;
  user_id: string | null;
  business_days_override: number | null;
  allow_acting_head: boolean;
  co_head_rule: CoHeadRule;
};

export type ApprovalPolicy = {
  id: string | null;
  doc_class: ApprovalDocClass;
  version: number;
  due_mode: ApprovalDueMode;
  default_step_business_days: number;
  allow_bulk: boolean;
  allow_return: boolean;
  allow_delegation: boolean;
  active: boolean;
  configured: boolean;
  created_by: string | null;
  created_at: string | null;
  steps: ApprovalPolicyStep[];
};

export type ApprovalPoliciesResponse = {
  items: ApprovalPolicy[];
  can_manage: boolean;
};

export type SaveApprovalPolicyRequest = {
  due_mode: ApprovalDueMode;
  default_step_business_days: number;
  allow_bulk: boolean;
  allow_return: boolean;
  allow_delegation: boolean;
  steps: ApprovalPolicyStepInput[];
};

export type ApprovalDelegation = {
  id: string;
  delegator_user_id: string;
  delegator_name: string | null;
  delegate_user_id: string;
  delegate_name: string | null;
  doc_classes: ApprovalDocClass[] | null;
  valid_from: string;
  valid_to: string;
  reason: string;
  revoked_at: string | null;
  revoked_by: string | null;
  created_by: string;
  created_at: string;
};

export type ApprovalDelegationsResponse = {
  items: ApprovalDelegation[];
  can_manage: boolean;
  max_days: number;
};

export type CreateApprovalDelegationRequest = {
  delegator_user_id?: string | null;
  delegate_user_id: string;
  doc_classes?: ApprovalDocClass[] | null;
  valid_from: string;
  valid_to: string;
  reason?: string | null;
};

export const APPROVAL_POLICIES_PATH = "/api/v1/approval-policies" as const;
export const APPROVAL_DELEGATIONS_PATH = "/api/v1/approval-delegations" as const;

export function settingsApiError(error: unknown): { code: string; message: string } | null {
  return error instanceof ApiError ? { code: error.code, message: error.message } : null;
}

export const approvalPoliciesQuery = {
  ...get("/api/v1/approval-policies"),
  retry: false,
};

export const saveApprovalPolicy = (docClass: ApprovalDocClass, body: SaveApprovalPolicyRequest) =>
  unwrap(api.PUT("/api/v1/approval-policies/{doc_class}", { params: { path: { doc_class: docClass } }, body }));

export const approvalDelegationsQuery = {
  ...get("/api/v1/approval-delegations"),
  retry: false,
};

export const createApprovalDelegation = (body: CreateApprovalDelegationRequest) =>
  unwrap(api.POST("/api/v1/approval-delegations", { body }));

export const revokeApprovalDelegation = (id: string) =>
  unwrap(api.POST("/api/v1/approval-delegations/{id}/revoke", { params: { path: { id } } }));

export function buildDelegationRequest(params: {
  delegatorUserId: string;
  delegateUserId: string;
  scope: "all" | ApprovalDocClass;
  validFrom: string;
  validTo: string;
  noteText: string;
}): CreateApprovalDelegationRequest {
  const delegator = params.delegatorUserId.trim();
  const note = params.noteText.trim();
  return {
    ...(delegator ? { delegator_user_id: delegator } : {}),
    delegate_user_id: params.delegateUserId.trim(),
    doc_classes: params.scope === "all" ? null : [params.scope],
    valid_from: params.validFrom.trim(),
    valid_to: params.validTo.trim(),
    ...(note ? { reason: note } : {}),
  };
}
