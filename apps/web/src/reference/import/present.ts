// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t } from "@console/i18n";

/** A target, diff or deferred field, worded as the employee field it fills. */
export const fieldLabel = (field: string) => {
  const id = `import.target.${field}`;
  return field === "home_branch_id" ? t("importRollback.homeBranch") : isMessageId(id) ? t(id) : field;
};
