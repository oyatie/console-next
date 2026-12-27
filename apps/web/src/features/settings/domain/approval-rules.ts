// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";

type AccessCatalog = components["schemas"]["AccessCatalog"];
type ApprovalDelegation = components["schemas"]["ApprovalDelegation"];

/** The server's limit on steps in one approval route. */
export const MAX_POLICY_STEPS = 20;

/** The server's limit on a delegation reason, in characters. */
export const MAX_DELEGATION_REASON = 500;

/**
 * The permissions a permission-holder step can route to, keyed domain::level as the server reads them: those a role can be
 * given, so a step never waits for a permission nobody can hold.
 */
export const grantKeys = (catalog: Pick<AccessCatalog, "domains">) =>
  catalog.domains.filter((d) => d.grantable).flatMap((d) => (d.enforced?.map((e) => e.level) ?? d.levels).map((level) => ({ key: `${d.domain}::${level}`, domain: d.domain, level })));

type DelegationStatus = "scheduled" | "active" | "ended" | "revoked";

/** Where a delegation stands on a Korean business day; its dates are inclusive. */
export function delegationStatus(item: Pick<ApprovalDelegation, "revoked_at" | "valid_from" | "valid_to">, today: string): DelegationStatus {
  if (item.revoked_at) return "revoked";
  if (item.valid_from > today) return "scheduled";
  if (item.valid_to < today) return "ended";
  return "active";
}
