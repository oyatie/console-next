// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";

/** Whether the reader holds Bank view anywhere: without it the account is never asked for. The whole number opens
 * only for a holder of Bank export, the grant the transfer file needs; the server decides at the person. */
export function useBankReadable() {
  const access = useQuery(myAccessQuery);
  const holds = (need: Parameters<typeof accessRefusal>[1]) => !!access.data && accessRefusal(access.data, need) !== "access_denied";
  return { access, readable: holds(operationAccess["GET /api/v1/employees/{id}/bank-account"]), revealable: holds({ domain: "bank", level: "export" }) };
}
