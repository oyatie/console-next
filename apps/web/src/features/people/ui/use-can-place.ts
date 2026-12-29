// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";

/** Whether the signed-in person may open the unplaced people: that page and its list need the right for the whole tenant. */
export function useCanPlace(asked = true) {
  const access = useQuery({ ...myAccessQuery, enabled: asked }).data;
  return Boolean(asked && access && accessRefusal(access, operationAccess["GET /api/v1/employees/import/unplaced"]) === null);
}
