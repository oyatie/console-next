// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";

type PayrollRun = components["schemas"]["PayrollRunSummary"];

export type RunLifecycleSheetKind =
  | "closeAttendance"
  | "calculate"
  | "submit"
  | "decide"
  | "withdraw"
  | "scheduleDisbursement"
  | "attestDisbursement"
  | "issuePayslips";

type RunStageAction =
  | { kind: "sheet"; sheet: RunLifecycleSheetKind; labelKey: string }
  | { kind: "approval"; labelKey: string }
  | { kind: "pane"; pane: "delivery"; labelKey: string };

/** `approvalsReleased`: the approvals document serves the decision only where that feature is released (the server
 *  answers 404 otherwise), so a submitted run is decided in its own sheet until then. `canWithdraw`: the server lets a
 *  submitted run go back to calculation, because nobody can approve it on the closed attendance it read. */
export function resolveRunStageAction(
  status: PayrollRun["status"],
  { approvalsReleased = false, canWithdraw = false }: { approvalsReleased?: boolean; canWithdraw?: boolean } = {},
): RunStageAction | null {
  if (status === "SUBMITTED" && canWithdraw) return { kind: "sheet", sheet: "withdraw", labelKey: "payrollRun.cta.withdraw" };
  switch (status) {
    case "STAGED":
    case "BLOCKED_LEGAL_GATE":
    case "READY_FOR_REVIEW":
      return { kind: "sheet", sheet: "closeAttendance", labelKey: "payrollRun.cta.closeAttendance" };
    case "ATTENDANCE_CLOSED":
      return { kind: "sheet", sheet: "calculate", labelKey: "payrollRun.cta.calculate" };
    case "CALCULATED":
      return { kind: "sheet", sheet: "submit", labelKey: "payroll.run.requestApproval" };
    case "SUBMITTED":
      return approvalsReleased
        ? { kind: "approval", labelKey: "payrollRun.cta.decide" }
        : { kind: "sheet", sheet: "decide", labelKey: "payrollRun.cta.decide" };
    case "REJECTED":
      return { kind: "sheet", sheet: "withdraw", labelKey: "payrollRun.cta.withdraw" };
    case "APPROVED":
      return { kind: "sheet", sheet: "scheduleDisbursement", labelKey: "payrollRun.cta.scheduleDisbursement" };
    case "DISBURSEMENT_SCHEDULED":
      return { kind: "sheet", sheet: "attestDisbursement", labelKey: "payrollRun.cta.attestDisbursement" };
    case "PAID":
      return { kind: "sheet", sheet: "issuePayslips", labelKey: "payrollRun.cta.issuePayslips" };
    case "ISSUED":
      return { kind: "pane", pane: "delivery", labelKey: "payrollRun.cta.viewDelivery" };
    default:
      return null;
  }
}

export function payrollErrorMessageKey(code: string): string | null {
  switch (code) {
    case "sod_violation":
    case "exceptions_open":
    case "nothing_calculated":
    case "preflight_blocked":
    case "payroll_register_deductions_mismatch":
    case "payroll_register_mismatch":
    case "payroll_earnings_mismatch":
    case "payroll_time_rate_mismatch":
    case "assessment_year_split":
    case "employer_insurance_year_unsupported":
    case "payroll.refuse.identity_unbound":
    case "no_deliverable_payslips":
    case "stale_version":
      return `payrollRun.error.${code}`;
    // The approval screens already word these two; payroll reuses their copy.
    case "approval_head_unresolved":
      return "approvals.viewer.headUnresolved";
    case "approval_delegation_sod_violation":
      return "approvals.viewer.delegationSod";
    default:
      return null;
  }
}

/** Minutes of a work date as a clock time; past midnight it goes on from 24:00. */
export const shiftTime = (minutes: number) => `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
