// SPDX-License-Identifier: LicenseRef-Proprietary
import { SERVED_CAPABILITIES, type ServedCapability } from "../domain/access";
import { useQuery } from "@tanstack/react-query";
import { released, useReleaseToggle } from "../../../lib/release-toggles";
import { authzApplies, authzQuery, servedAuthzApplies } from "../api";

const INTEGRITY_CAPABILITIES: ReadonlySet<ServedCapability> = new Set([
  "served_integrity_findings",
  "served_integrity_triage",
]);

/** Build availability and permission come from the same server projection. */
export function useDocumentsServed() {
  const q = useQuery({ ...authzQuery, enabled: authzApplies() });
  return !q.isError && (q.data?.capabilities?.some((c) => c.feature === "documents" && c.permission !== "request_only") ?? false);
}

type Capabilities = Awaited<ReturnType<typeof authzQuery.queryFn>>["capabilities"];

/** The evidence register handlers require an org-wide grant and a build with docs mounted. */
const canReadEvidence = (caps?: Capabilities) =>
  caps?.some(cap => cap.feature === "documents" && cap.org_wide && cap.permission !== "request_only") ?? false;

export function canUseServed(feature: ServedCapability, caps?: Capabilities) {
  if (INTEGRITY_CAPABILITIES.has(feature) && !released("integrity-findings")) return false;
  if (feature === "lifecycle_manage") return caps?.some(cap => cap.feature === feature && cap.org_wide && cap.permission !== "request_only") ?? false;
  return feature === "documents" ? canReadEvidence(caps) : caps?.some(cap => cap.feature === feature && cap.permission !== "request_only") ?? false;
}

/**
 * A reader that joins later subscribes then, not by turning `enabled` on: an observer enabled late refetches a read
 * that already failed (TanStack skips the app's retryOnMount there), and that background retry puts the shared read
 * back to pending for every screen reading it. Subscribing follows the mount rule, so a failed read stays failed.
 */
const lateRead = (enabled: boolean) => ({ ...authzQuery, enabled: servedAuthzApplies(), subscribed: enabled });

export function useServedCapability(feature: ServedCapability, enabled = true) {
  const integrityFindingsReleased = useReleaseToggle("integrity-findings");
  const q = useQuery(lateRead(enabled));
  if (INTEGRITY_CAPABILITIES.has(feature) && !integrityFindingsReleased) return false;
  return !q.isError && canUseServed(feature, q.data?.capabilities);
}

/** Navigation uses one mounted-module answer for the audit alternatives and evaluation entry. */
export function useServedDestinations(enabled = true) {
  const integrityFindingsReleased = useReleaseToggle("integrity-findings");
  const q = useQuery(lateRead(enabled));
  const caps = q.isError ? undefined : q.data?.capabilities;
  return {
    /** The first answer is still on its way: a menu built now would gain entries when it lands. An unsubscribed read waits on nobody. */
    pending: enabled && q.isLoading,
    consents: canUseServed("served_location_consent_ledger", caps), evidenceVault: canReadEvidence(caps),
    findings: integrityFindingsReleased && canUseServed("served_integrity_findings", caps),
    served: SERVED_CAPABILITIES.filter(feature =>
      (!INTEGRITY_CAPABILITIES.has(feature) || integrityFindingsReleased) && canUseServed(feature, caps),
    ),
  };
}
