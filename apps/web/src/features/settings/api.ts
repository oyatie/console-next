// SPDX-License-Identifier: LicenseRef-Proprietary
import { api, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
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
  | "GRANT_HOLDER"
  | "NAMED_USER";
export type CoHeadRule = "ANY" | "ALL";

type Schemas = components["schemas"];

// Responses may carry a class, kind, mode or rule added after this client was built: they are plain strings.
export type ApprovalPolicy = Schemas["ApprovalPolicy"];
export type ApprovalDelegation = Schemas["ApprovalDelegation"];
export { ApiError } from "@console/api";

/** A step as edited: the server's values, kept as given even where this client does not know them. */
export type ApprovalPolicyStepInput = Omit<Schemas["ApprovalPolicyStep"], "id">;

export type SaveApprovalPolicyRequest = Omit<Schemas["SaveApprovalPolicyRequest"], "due_mode" | "steps"> & {
  due_mode: string;
  steps: ApprovalPolicyStepInput[];
};

type CreateApprovalDelegationRequest = {
  delegate_user_id: string;
  doc_classes?: ApprovalDocClass[] | null;
  valid_from: string;
  valid_to: string;
  reason?: string | null;
};

export const APPROVAL_POLICIES_PATH = "/api/v1/approval-policies" as const;
export const APPROVAL_DELEGATIONS_PATH = "/api/v1/approval-delegations" as const;

export const approvalPoliciesQuery = {
  ...get("/api/v1/approval-policies"),
  retry: false,
};

/**
 * A value this client does not know came from the server and goes back unchanged, so saving never rewrites it;
 * the server validates every value against the set it accepts.
 */
export const saveApprovalPolicy = (docClass: string, body: SaveApprovalPolicyRequest) =>
  unwrap(api.PUT("/api/v1/approval-policies/{doc_class}", {
    params: { path: { doc_class: docClass as ApprovalDocClass } },
    body: body as Schemas["SaveApprovalPolicyRequest"],
  }));

export const approvalDelegationsQuery = {
  ...get("/api/v1/approval-delegations"),
  retry: false,
};

/** People the caller may see, searched by name or employee number; an id is a user (account) id. */
export const approverSearchQuery = (search: string) =>
  get("/api/v1/directory/people", { params: { query: { ...(search ? { search } : {}), limit: 20, include_inactive: false } } });

/** The Access catalog: its grantable domains and their levels are the permissions a permission-holder step routes to. */
export const accessCatalogQuery = get("/api/v1/access/catalog");

/** One saved approver, to name a stored user id that the first search page does not hold. */
export const approverQuery = (id: string) => ({ ...get("/api/v1/users/{id}", { params: { path: { id } } }), retry: false });

export const createApprovalDelegation = (body: CreateApprovalDelegationRequest) =>
  unwrap(api.POST("/api/v1/approval-delegations", { body }));

export const revokeApprovalDelegation = (id: string) =>
  unwrap(api.POST("/api/v1/approval-delegations/{id}/revoke", { params: { path: { id } } }));

/** A delegation is always the caller's own: the server refuses one made for someone else. */
export function buildDelegationRequest(params: {
  delegateUserId: string;
  scope: "all" | ApprovalDocClass;
  validFrom: string;
  validTo: string;
  noteText: string;
}): CreateApprovalDelegationRequest {
  const note = params.noteText.trim();
  return {
    delegate_user_id: params.delegateUserId.trim(),
    doc_classes: params.scope === "all" ? null : [params.scope],
    valid_from: params.validFrom.trim(),
    valid_to: params.validTo.trim(),
    ...(note ? { reason: note } : {}),
  };
}
