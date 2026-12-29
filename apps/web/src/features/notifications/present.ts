// SPDX-License-Identifier: LicenseRef-Proprietary
import { t, type MessageId } from "@console/i18n";
import { codeText } from "../../lib/code-text";

/** Words for the codes a notice stores (its category, or the kind or screen it links to); the longer prefix first. */
const labels: readonly (readonly [prefix: string, label: MessageId])[] = [
  ["platform.request", "cases.title"],
  ["platform-requests", "cases.title"],
  ["tenant.ops_recovery", "opsRecovery.title"],
  ["tenant.domain", "shellRoutes.companyDomain"],
  ["settings/company-domain", "shellRoutes.companyDomain"],
  ["tenant.go_live", "shellRoutes.setupGoLive"],
  ["settings/audit", "shellRoutes.auditLog"],
  ["org_change", "shellRoutes.orgChanges"],
  ["payroll.bank_account", "account.selfEdit.bankAccount"],
  ["payroll_run", "shellRoutes.payrollRun"],
  ["employee.bank_account", "account.selfEdit.bankAccount"],
  ["employee_bank_account", "account.selfEdit.bankAccount"],
  ["employee", "shellRoutes.peopleCard"],
  ["period_lock", "shellRoutes.peoplePeriodLocks"],
  ["account_link", "shellRoutes.peopleAccounts"],
  ["sign_in", "auth.login.title"],
  ["account", "shell.account"],
  ["workflow_run", "shell.link.approvals"],
  ["leave_request", "approvals.source.leave"],
  ["notice", "bulletin.noun"],
];

/** A stored code in words: its label, "Other" for one this build does not know. Text the server wrote is kept. */
export const categoryLabel = (code: string) => {
  const label = labels.find(([prefix]) => code.startsWith(prefix))?.[1];
  // The oldest categories are stored as Korean words; the catalog names them in the reader's language.
  return codeText(`notificationCenter.category.${code}`, label ? t(label) : /^[a-z0-9]+([._/-][a-z0-9]+)*$/.test(code) ? t("notificationCenter.otherCategory") : code);
};
