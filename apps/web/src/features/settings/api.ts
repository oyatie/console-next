// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError, api, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { get } from "../../lib/query";
import { COMMAND_NOT_APPLIED } from "../../lib/react/command";
import { settingHistoryQuery } from "../../reference/settings/api";
import type { SaveApprovalPolicyRequest } from "./domain/approval-policy-draft";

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

/** What `request` saved, for a change whose answer was lost: sent again it would carry a new signature and be a second change. */
export async function savedSetting(key: string, entityId: string | null, request: string): Promise<components["schemas"]["SettingChange"] | typeof COMMAND_NOT_APPLIED> {
  const outcome = await get("/api/v1/requests/{key}", { params: { path: { key: request } } }).queryFn().catch((error: unknown) => {
    if (error instanceof ApiError && error.status === 404 && error.code === "request_not_found") return null;
    throw error;
  });
  if (!outcome) return COMMAND_NOT_APPLIED;
  if (outcome.state === "PROCESSING") throw new ApiError(409, "command_processing", "");
  const row = outcome.state === "APPLIED" ? (await settingHistoryQuery(key, entityId).queryFn()).items.find((item) => item.command_id === outcome.id) : undefined;
  // Refused, run out, or taken back since: the request has ended and nothing of it stands.
  if (!row) throw new ApiError(409, "command_settled", "", [], outcome.id);
  return { ...row, key };
}
