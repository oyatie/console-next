// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { checklistRef } from "../../../reference/entity/api";

/**
 * Whether the registration cancel is offered: only before go-live (the server refuses it after, phase_not_setup), and only
 * to an org-wide employee manager, as the server decides it; the roster has already read this access.
 */
export function useSetupCancel() {
  const setup = useQuery({ ...checklistRef, retry: false }).data?.phase === "SETUP";
  const access = useQuery({ ...myAccessQuery, refetchOnMount: false }).data;
  return setup && !!access && accessRefusal(access, operationAccess["POST /api/v1/employees/setup-deletes"]) === null;
}
