// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal, type AccessRequirement } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { homeEmployeeFacetsQuery, homeOrgStructureQuery } from "../api";
import type { AttentionInboxItem } from "../domain/inbox-filter";
import { joinLate } from "../../../lib/query";

/**
 * The bands' reads. `held` until each read the reader may make has answered, a failure included: the page draws its
 * deadline strip and the bands together after that, so neither a band landing nor its placeholder resizes the pane.
 */
export function useWorklistLowerReads({ enabled, orgNeed, canOrgStructure }: {
  enabled: boolean;
  orgNeed?: AccessRequirement;
  canOrgStructure?: boolean;
}) {
  const access = useQuery({ ...myAccessQuery, enabled: joinLate(enabled) });
  const granted = enabled ? access.data : undefined;
  const canDirectory = Boolean(granted && accessRefusal(granted, operationAccess["GET /api/v1/employees"]) === null);
  const canOrg =
    canOrgStructure ??
    Boolean(granted && accessRefusal(granted, orgNeed ?? operationAccess["GET /api/v1/org-structure"]) === null);
  const facets = useQuery({ ...homeEmployeeFacetsQuery(), enabled: enabled && canDirectory });
  const structure = useQuery({ ...homeOrgStructureQuery(), enabled: enabled && canOrg });
  const held = enabled && (access.isPending || (canDirectory && facets.isPending) || (canOrg && structure.isPending));
  return { canDirectory, canOrg, facets, structure, held };
}

/**
 * The rows the lower pane draws: the unfiltered list's, kept through a filter's read and its placeholder. The pane sits
 * on the page's foot, so a filter that changed its rows would move it. `undefined` (no pane) while the bands' reads are
 * `held`, and until the unfiltered list has answered: a link straight to a filter draws no pane for that list to redraw.
 */
export function useLowerPaneItems(
  unfiltered: boolean,
  inbox: { isSuccess: boolean; isPlaceholderData: boolean; dataUpdatedAt: number },
  items: AttentionInboxItem[],
  held: boolean,
) {
  const [cache, setCache] = useState<{ updatedAt: number; items: AttentionInboxItem[] }>();
  if (unfiltered && inbox.isSuccess && !inbox.isPlaceholderData && cache?.updatedAt !== inbox.dataUpdatedAt) {
    setCache({ updatedAt: inbox.dataUpdatedAt, items });
  }
  if (held) return undefined;
  return unfiltered && !inbox.isPlaceholderData ? items : cache?.items;
}
