// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";

type OvertimeSource = components["schemas"]["AttendanceOvertimeRegister"]["sources"][number];

export function overtimeCsv(sources: readonly OvertimeSource[]) {
  const headers = ["employee_id", "work_date", "from_minutes", "to_minutes", "entry_id", "evidence_kind", "evidence_id",
    "pay_component", "settlement_state", "attendance_category", "reason_code", "recognised",
    "prior_rejection_id", "prior_rejection_reason", "imported_gross_won", "imported_won", "entitlement_won"];
  const rows = sources.flatMap(s => (s.pay_components.length ? s.pay_components : [""]).map(component => [
    s.employee_id, s.work_date, s.from_minutes, s.to_minutes, s.entry_id, s.evidence_kind ?? "", s.evidence_id ?? "",
    component, s.settlement_state, s.attendance_category, s.reason_code, String(s.recognised),
    s.prior_rejection_id ?? "", s.prior_rejection_reason ?? "", "", "", "",
  ]));
  return { headers, rows };
}
