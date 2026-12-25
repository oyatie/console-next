// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { locksQuery } from "../../../reference/periods/api";
import { lockCovering } from "../../../reference/periods/domain/lock";
import { buttonClass } from "../../../ui/button/button-class";
import type { PayrollException } from "../api";
import { daysByMonth } from "../domain/days-by-month";
import s from "./payroll-console.module.css";

/**
 * From a question about days without a record to where they are entered: the month grid with the person's days
 * selected. While a lock is in force over them it goes by that lock's unlock, filled in, which leads on to the grid.
 * Whoever may not read the locks goes to the grid, which names the lock.
 */
export function EnterDays({ exc, payGroup }: { exc: PayrollException; payGroup?: string | null }) {
  const months = daysByMonth(exc.detail.uncounted_days ?? []);
  const row = exc.employee_id;
  const locks = useQuery({ ...locksQuery, enabled: months.length > 0 && Boolean(row), retry: false });
  if (!row) return null;
  const covering = (locks.data?.items ?? []).filter(lock => !lock.payGroupId || lock.payGroupId === payGroup);
  return months.map(({ month, from, to }) => {
    const lock = lockCovering(covering, from, "payroll");
    const look = { className: buttonClass("secondary", { size: "sm", className: s.nowrap }), preload: false } as const;
    return lock
      ? <Link key={month} {...look} to="/people/period-locks" search={{ unlock: lock.id, row, from, to }}>{t("payrollRun.exceptions.unlockDays", { month: fmtMonth(month) })}</Link>
      : <Link key={month} {...look} to="/attendance" search={{ tab: "month", month, row, from, to }}>{t("payrollRun.exceptions.enterDays", { month: fmtMonth(month) })}</Link>;
  });
}
