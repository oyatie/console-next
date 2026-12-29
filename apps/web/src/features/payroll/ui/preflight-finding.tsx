// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import type { PayrollPreflight } from "../api";
import type { PayrollRunDetail } from "../domain/run-register";
import { preflightNote } from "../present";
import { LockRunPeriod } from "./run-period-lock";
import s from "./payroll-console.module.css";

/** What one check of the close found. A line that only informs has no state, a wage unit nobody gave has its place to enter it, and an open period its lock. */
export function PreflightFinding({ check: c, run }: { check: PayrollPreflight["checks"][number]; run: PayrollRunDetail["run"] }) {
  const note = preflightNote(c.note);
  return (
    <>
      {(c.key !== "unrecorded_days" || c.warn) && (
        <Chip tone={c.ok && !c.warn ? "ok" : c.warn ? "warn" : "danger"}>
          {c.ok && !c.warn ? t("enum.checklistState.DONE") : c.warn ? t("attendance.close.warningChip") : t("attendance.close.blockerChip")}
        </Chip>
      )}
      {note && <span>{note}</span>}
      {c.key === "unrecorded_days" && c.blocking_refs[0] && (
        <Link to="/payroll/employees/$employeeId" params={{ employeeId: c.blocking_refs[0] }} search={{ period: undefined, pay_date: undefined }}
          className={buttonClass("ghost", { size: "sm", className: s.nowrap })}>
          {t("payrollRun.preflight.enterWageUnit")}
        </Link>
      )}
      {c.key === "period_lock" && !c.ok && <LockRunPeriod run={run} check={c} />}
    </>
  );
}
