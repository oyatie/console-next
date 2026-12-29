// SPDX-License-Identifier: LicenseRef-Proprietary
import { describe, expect, test } from "vitest";
import { payrollErrorMessageKey, resolveRunStageAction } from "./run-lifecycle";

describe("resolveRunStageAction", () => {
  test("maps each run stage to its expected primary sheet or pane CTA", () => {
    expect(resolveRunStageAction("STAGED")).toEqual({ kind: "sheet", sheet: "closeAttendance", labelKey: "payrollRun.cta.closeAttendance" });
    expect(resolveRunStageAction("BLOCKED_LEGAL_GATE")).toEqual({ kind: "sheet", sheet: "closeAttendance", labelKey: "payrollRun.cta.closeAttendance" });
    expect(resolveRunStageAction("READY_FOR_REVIEW")).toEqual({ kind: "sheet", sheet: "closeAttendance", labelKey: "payrollRun.cta.closeAttendance" });
    expect(resolveRunStageAction("ATTENDANCE_CLOSED")).toEqual({ kind: "sheet", sheet: "calculate", labelKey: "payrollRun.cta.calculate" });
    expect(resolveRunStageAction("CALCULATED")).toEqual({ kind: "sheet", sheet: "submit", labelKey: "payroll.run.requestApproval" });
    expect(resolveRunStageAction("REJECTED")).toEqual({ kind: "sheet", sheet: "withdraw", labelKey: "payrollRun.cta.withdraw" });
    expect(resolveRunStageAction("APPROVED")).toEqual({ kind: "sheet", sheet: "scheduleDisbursement", labelKey: "payrollRun.cta.scheduleDisbursement" });
    expect(resolveRunStageAction("DISBURSEMENT_SCHEDULED")).toEqual({ kind: "sheet", sheet: "attestDisbursement", labelKey: "payrollRun.cta.attestDisbursement" });
    expect(resolveRunStageAction("PAID")).toEqual({ kind: "sheet", sheet: "issuePayslips", labelKey: "payrollRun.cta.issuePayslips" });
    expect(resolveRunStageAction("ISSUED")).toEqual({ kind: "pane", pane: "delivery", labelKey: "payrollRun.cta.viewDelivery" });
  });

  test("a submitted run is decided in its own sheet unless the approvals feature is released", () => {
    expect(resolveRunStageAction("SUBMITTED", { approvalsReleased: true })).toEqual({ kind: "approval", labelKey: "payrollRun.cta.decide" });
    expect(resolveRunStageAction("SUBMITTED", { approvalsReleased: false })).toEqual({ kind: "sheet", sheet: "decide", labelKey: "payrollRun.cta.decide" });
    expect(resolveRunStageAction("SUBMITTED")).toEqual({ kind: "sheet", sheet: "decide", labelKey: "payrollRun.cta.decide" });
  });

  // Nobody can approve it on the closed attendance it read, which has changed since: it goes back to calculation.
  test("a submitted run the server lets withdraw offers the withdrawal instead of the decision", () => {
    const withdraw = { kind: "sheet", sheet: "withdraw", labelKey: "payrollRun.cta.withdraw" };
    expect(resolveRunStageAction("SUBMITTED", { approvalsReleased: true, canWithdraw: true })).toEqual(withdraw);
    expect(resolveRunStageAction("SUBMITTED", { canWithdraw: true })).toEqual(withdraw);
    expect(resolveRunStageAction("SUBMITTED", { approvalsReleased: true, canWithdraw: false })).toEqual({ kind: "approval", labelKey: "payrollRun.cta.decide" });
  });
});

describe("payrollErrorMessageKey", () => {
  test("maps authoritative payroll refusal codes and ignores unknown codes", () => {
    expect(payrollErrorMessageKey("sod_violation")).toBe("payrollRun.error.sod_violation");
    expect(payrollErrorMessageKey("exceptions_open")).toBe("payrollRun.error.exceptions_open");
    expect(payrollErrorMessageKey("nothing_calculated")).toBe("payrollRun.error.nothing_calculated");
    expect(payrollErrorMessageKey("preflight_blocked")).toBe("payrollRun.error.preflight_blocked");
    expect(payrollErrorMessageKey("payroll.refuse.identity_unbound")).toBe("payrollRun.error.payroll.refuse.identity_unbound");
    expect(payrollErrorMessageKey("no_deliverable_payslips")).toBe("payrollRun.error.no_deliverable_payslips");
    expect(payrollErrorMessageKey("payroll_upload_in_progress")).toBe("payrollRun.error.payroll_upload_in_progress");
    expect(payrollErrorMessageKey("payroll_assessment_claimed")).toBe("payrollRun.error.payroll_assessment_claimed");
    for (const code of ["payroll_overtime_not_itemized", "payroll_held_overtime_unverified", "payroll_carried_overtime_unverified", "payroll_carried_overtime_unpaid", "payroll_source_outdated"])
      expect(payrollErrorMessageKey(code)).toBe(`payrollRun.error.${code}`);
    expect(payrollErrorMessageKey("stale_version")).toBe("payrollRun.error.stale_version");
    expect(payrollErrorMessageKey("invalid_transition")).toBe("crud.refused.stale_revision");
    expect(payrollErrorMessageKey("already_resolved")).toBe("payrollRun.error.already_resolved");
    expect(payrollErrorMessageKey("approval_head_unresolved")).toBe("approvals.viewer.headUnresolved");
    expect(payrollErrorMessageKey("approval_delegation_sod_violation")).toBe("approvals.viewer.delegationSod");
    expect(payrollErrorMessageKey("unexpected_code")).toBeNull();
  });
});
