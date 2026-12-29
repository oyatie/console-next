// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";

/** Whether the reader may open the period locks; undefined until their access is read. */
export function useMayLock() {
  const access = useQuery(myAccessQuery).data;
  return access && accessRefusal(access, operationAccess["GET /api/v1/period-locks"]) === null;
}
