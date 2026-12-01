// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { authzQuery } from "../../../reference/authz/api";
export function useWorkAccess() {
  const query = useQuery(authzQuery);
  const caps = query.data?.capabilities ?? [];
  return {
    user: query.data?.user_id,
    roles: query.data?.roles ?? [],
    can: (feature: string, branch?: string, requestOnly = false) =>
      caps.some(
        (c) =>
          c.feature === feature &&
          (c.permission === "allow" || (requestOnly && c.permission === "request_only")) &&
          (!branch || c.branch_scope.kind === "all" || c.branch_scope.branches?.includes(branch)),
      ),
  };
}
