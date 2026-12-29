// SPDX-License-Identifier: LicenseRef-Proprietary
import type { WageSource } from "./wage-source-sheet";

export const overtimeHeaders = ["imported_gross_won", "work_date", "from_minutes", "to_minutes", "entry_id",
  "evidence_kind", "evidence_id", "pay_component", "imported_won", "entitlement_won"] as const;
export const uuidPattern = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

export function readReconciliation(employee_id: string, field: (key: typeof overtimeHeaders[number]) => string): WageSource["reconciliation"] | false {
  if (overtimeHeaders.every(key => !field(key))) return undefined;
  const integer = (key: typeof overtimeHeaders[number]) => /^\d+$/.test(field(key)) ? Number(field(key)) : NaN;
  const imported_gross_won = integer("imported_gross_won");
  if (!Number.isSafeInteger(imported_gross_won)) return false;
  if (overtimeHeaders.slice(1).every(key => !field(key))) return { imported_gross_won, items: [] };
  const from_minutes = integer("from_minutes"), to_minutes = integer("to_minutes");
  const imported_won = integer("imported_won"), entitlement_won = integer("entitlement_won");
  const work_date = field("work_date"), entry_id = field("entry_id"), evidence_id = field("evidence_id");
  const evidence_kind = field("evidence_kind"), pay_component = field("pay_component");
  if (![from_minutes, to_minutes, imported_won, entitlement_won].every(Number.isSafeInteger)
    || from_minutes >= to_minutes || to_minutes > 2880 || !uuidPattern.test(entry_id) || !uuidPattern.test(evidence_id)
    || !/^\d{4}-\d{2}-\d{2}$/.test(work_date)
    || (pay_component !== "OVERTIME" && pay_component !== "NIGHT" && pay_component !== "HOLIDAY")
    || (evidence_kind !== "DECISION" && evidence_kind !== "EXCEPTION_RESOLUTION" && evidence_kind !== "SCHEDULE")) return false;
  return { imported_gross_won, items: [{ work: { employee_id, work_date, from_minutes, to_minutes, entry_id, evidence_kind, evidence_id },
    pay_component, imported_won, entitlement_won }] };
}
