// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal, type AccessRequirement } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { requirementText } from "../../../reference/authz/present";

/** The register file carries the wage ledger's pay figures, so it needs the wage ledger's grant. */
const REGISTER_FILE_NEED = operationAccess["GET /api/v1/payroll/runs/{id}/wage-ledger"];

const needText = (need: AccessRequirement) => t("payroll.exports.needAccess", { requirement: requirementText(need) });

/** Why the account may not take a payroll download yet, named before it is tried; null when it may. */
export function useExportAccess() {
  const access = useQuery(myAccessQuery);
  const refused = (need: AccessRequirement) => !access.data || accessRefusal(access.data, need) !== null;
  return {
    // Unknown access never blocks a server export: the server still refuses one the account may not take.
    serverBlock: (need: AccessRequirement) => (access.data && refused(need) ? needText(need) : null),
    // No server check stands behind a file the browser builds, so it waits until access allows it: checking while the
    // read is out, refused once it is in (or failed).
    registerBlock: access.isPending
      ? t("payroll.exports.checkingAccess")
      : refused(REGISTER_FILE_NEED) ? needText(REGISTER_FILE_NEED) : null,
  };
}
