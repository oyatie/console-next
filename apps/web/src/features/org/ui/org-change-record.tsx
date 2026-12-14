// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { useCan } from "../../../reference/authz/ui/use-can";
import { changeQuery } from "../api";
import { OrgChangeConsole } from "./org-change-console";
import { useChangeNames } from "./use-change-names";

const route = getRouteApi("/app/org/changes/$id");

/** One org change: what it changes, where it stands, and the next step it asks of this viewer. */
export function OrgChange() {
  const { id } = route.useParams();
  // Opened from the list or Home, the record re-reads at once: the row just seen may be newer than the cache.
  const change = useQuery({ ...changeQuery(id), refetchOnMount: "always" });
  const can = useCan();
  const n = useChangeNames();
  // Until that re-read lands, a cached record stays off screen: a newer one (rejected meanwhile, say) would
  // otherwise land a moment later and move every action on the page under a pointer already on one.
  const [opened] = useState(Date.now);
  const settling = n.pending || (change.isFetching && change.dataUpdatedAt < opened);
  const q = settling ? { ...change, isPending: true } : change;
  // One record per change: a receipt never follows a link to another change.
  return <OrgChangeConsole key={id} q={q} n={n} can={can} refetch={change.refetch} />;
}
