// SPDX-License-Identifier: LicenseRef-Proprietary
import { codeOf } from "../../../reference/crud/present";
import { t } from "@console/i18n";
import { Link } from "@tanstack/react-router";

export function membershipRemedy(error: unknown) {
  if (codeOf(error) !== "pay_group_roster_ambiguous") return undefined;
  return <MembersLink />;
}

/** Where people are put into pay groups. */
export function MembersLink({ className }: { className?: string }) {
  return <Link to="/payroll/setup/members" className={className}>{t("payroll.members.title")}</Link>;
}
