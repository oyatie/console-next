// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { authzQuery } from "../../../reference/authz/api";

export function useEquipmentPermissions() {
  const query = useQuery(authzQuery);
  const caps = query.isSuccess ? query.data.capabilities : [];
  return {
    user: query.data?.user_id,
    query,
    can(feature: string, branch?: string) {
      return caps.some(
        (cap) =>
          cap.feature === feature &&
          cap.permission === "allow" &&
          (!branch || cap.branch_scope.kind === "all" || cap.branch_scope.branches?.includes(branch)),
      );
    },
  };
}
