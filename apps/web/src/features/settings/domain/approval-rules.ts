// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ApprovalDelegation } from "../api";

/** The server's limit on steps in one approval route. */
export const MAX_POLICY_STEPS = 20;

/** The server's limit on a delegation reason, in characters. */
export const MAX_DELEGATION_REASON = 500;

export type DelegationStatus = "scheduled" | "active" | "ended" | "revoked";

/** Where a delegation stands on a Korean business day; its dates are inclusive. */
export function delegationStatus(item: Pick<ApprovalDelegation, "revoked_at" | "valid_from" | "valid_to">, today: string): DelegationStatus {
  if (item.revoked_at) return "revoked";
  if (item.valid_from > today) return "scheduled";
  if (item.valid_to < today) return "ended";
  return "active";
}
