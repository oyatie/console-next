// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { freshOnOpen } from "../../../lib/query";
import { useSettled } from "../../../lib/react/settled";
import { ApiError } from "../../../reference/authz/api";
import { accessSummary } from "../../../reference/org/domain/access-moves";
import { accessMovesQuery } from "../api";

/**
 * What a decision on a change is made on. What becomes of the access on a closing department is read apart from the
 * change, so the decision names the version of the choices that are drawn (`access`: they in one line).
 * `unread`: why they could not be drawn; then nothing is decided.
 */
export function useShownChange(d: components["schemas"]["OrgChangeDetail"] | undefined) {
  const closes = d?.proposal.some((op) => op.op === "DISSOLVE_ORG_UNIT") ?? false;
  // `closes` is known only after the mount: without `staleTime: 0` what a row read a moment ago is not read again, and `reading` never ends.
  const q = freshOnOpen(useQuery({ ...accessMovesQuery(d?.id ?? ""), enabled: closes, refetchOnMount: "always", staleTime: 0 }));
  const version = q.data?.version ?? d?.version;
  return {
    version,
    settled: useSettled(version),
    // A failed read that is made again forgets its error, and counts as fetched all the while.
    reading: closes && (q.isPending || (!q.data && !q.error)),
    unread: closes && !q.isPending && !q.data ? q.error : null,
    access: accessSummary(q.data?.moves ?? []),
  };
}

/** A row does not say what becomes of the access: once that changed or could not be read, the change's page is the way on. */
export const mustOpen = ({ unread }: Pick<ReturnType<typeof useShownChange>, "unread">, error: unknown) =>
  Boolean(unread) || (error instanceof ApiError && error.code === "lifecycle.refuse.stale_version");
