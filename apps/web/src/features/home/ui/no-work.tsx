// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { useEmployeeLink } from "../../../reference/person/ui/use-employee-link";
import { buttonClass } from "../../../ui/button/button-class";
import { EmptyState } from "../../../ui/empty-state";

const OWN_PAGES = [
  { to: "/payslips", label: "shell.title.payslip" },
  { to: "/leave", label: "shell.title.leave" },
  { to: "/me/attendance", label: "shell.link.meAttendance" },
  { to: "/account", label: "shell.account" },
] as const;

/** Home for an account that handles nobody else's work: an employee's own pages, or their account when no record is linked. */
export function NoWork({ rows }: { rows: number }) {
  const { linked } = useEmployeeLink();
  // Beside a task of their own (another passkey) the page must not say there is none.
  if (rows && !linked) return null;
  return <EmptyState title={t(rows ? "shell.link.meDesk" : "home.noWork.title")} reason={linked ? null : t("home.noWork.reason")}
    actions={(linked ? OWN_PAGES : OWN_PAGES.slice(-1)).map(page => <Link key={page.to} to={page.to} className={buttonClass(linked ? undefined : "primary")}>{t(page.label)}</Link>)} />;
}
