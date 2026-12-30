// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { readGroup, type ReadState } from "../../../lib/react/query-view";
import { branchesQuery } from "../../../reference/org/api";
import { treeQuery } from "../api";

/** Attendance URLs carry workplace ids. Only branch-based operations cross this boundary.
 * A legacy branch link must also name an actual branch. Never widen a missing binding to the organization.
 * `one` is for a list the server gives a workplace at a time to whoever does not read the whole company: the first one until another is picked. */
export function useAttendanceBranch(picked?: string, needNames = false, one = false) {
  const tree = useQuery(treeQuery());
  const places = tree.data?.nodes?.filter(node => node.kind === "WORKPLACE") ?? [];
  const wp = picked ?? (one ? places.find(node => node.branch_id)?.id : undefined);
  const selected = places.find(node => node.id === wp) ?? (wp ? places.find(node => node.branch_id === wp) : undefined);
  // Current trees include the binding. Only old links or trees require
  // the branch directory, which a workplace reader may not be able to list.
  const fallback = !tree.isPending && !tree.error &&
    (wp ? selected?.branch_id === undefined : needNames && (!places.length || places.some(node => node.branch_id === undefined)));
  const branches = useQuery({ ...branchesQuery, enabled: fallback });
  const known = fallback && Array.isArray(branches.data) ? branches.data : [];
  const legacy = known.find(branch => branch.id === wp);
  const branch = selected?.branch_id === null ? undefined : selected?.branch_id ?? legacy?.id;
  const workplace = (id: string) => places.find(node => node.branch_id === id);
  const name = (id: string) => workplace(id)?.name ?? known.find(item => item.id === id)?.name;
  const reads = fallback ? [tree, branches] : [tree];
  const ready = reads.every(query => !query.error && !query.isPending && !query.isPlaceholderData);
  const bound = one || Boolean(wp);
  const unavailable = bound && ready && !branch;
  const enabled = !bound || (ready && Boolean(branch));
  return {
    branch, name, enabled, unavailable,
    picker: selected?.id ?? (wp && workplace(wp)?.id) ?? wp,
    workplaceId: (id: string) => workplace(id)?.id ?? id,
    read: (q: ReadState) => readGroup(enabled ? [...reads, q] : reads),
  };
}
