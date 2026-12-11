// SPDX-License-Identifier: LicenseRef-Proprietary
import { get } from "../../../lib/query";

/** Capability-gated attendance month summary peek for the Console roster side pane. */
export const personMonthPeekQuery = (employee_id: string, month: string) =>
  get("/api/v1/attendance/people/{employee_id}/month", { params: { path: { employee_id }, query: { month } } });

/** Capability-gated payslip draft summary peek (including social insurances) for the Console roster side pane. */
export const payslipDraftPeekQuery = (employeeId: string, period: string, pay_date: string) =>
  get("/api/v1/payroll/employees/{employeeId}/payslip-draft", { params: { path: { employeeId }, query: { period, pay_date } } });
