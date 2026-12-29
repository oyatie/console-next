// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t, type MessageId } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { components } from "@console/api/schema";
import { ID_TYPE, PAY_UNIT, label } from "../../../lib/labels";
import { phoneDisplay } from "../../../lib/pure/formats";
import { reasonLabel } from "../../../lib/reason-codes";
import { fullAddress, isMasked } from "../domain/card";
import { FIELDS, type Field } from "../domain/corrections";
import { valueText } from "../present";
import { WORK_ARRANGEMENTS } from "../domain/roster-facts";

type Schemas = components["schemas"];

const CORRECTION_FIELD_KEYS: Record<string, string> = {
  name: "empCard.f.name",
  name_en: "empCard.f.nameEn",
  name_hanja: "empCard.f.nameAlt",
  phone: "empCard.f.phone",
  hire_date: "empCard.f.hire",
  exit_date: "roster.col.lastDay",
  exit_reason: "exit.field.reason",
  birth_date: "empCard.f.birth",
  sex: "empCard.f.sex",
  address: "empCard.f.address",
  work_email: "empCard.f.workEmail",
  personal_email: "empCard.f.personalEmail",
  nationality: "empCard.f.nationality",
  register_note: "empCard.f.registerNote",
  employment_type: "empCard.f.type",
  base_pay: "people.field.basePay",
  pay_unit: "facts.payUnit",
  employee_number: "people.col.number",
  job: "empCard.f.job",
  position: "empCard.f.position",
  grade_id: "empCard.f.grade",
  job_title_id: "empCard.f.position",
  position_kind_id: "empCard.f.title",
  job_id: "empCard.f.job",
  job_family_id: "empCard.f.family",
  probation_end_date: "empCard.f.probation",
  contract_end_date: "empCard.f.contractEnd",
  group_service_start_date: "empCard.f.group",
  residence_status: "rosterFacts.residenceStatus",
  residence_end_date: "rosterFacts.residenceEnd",
  first_hire_date: "rosterFacts.firstHire",
  leave_base_date: "rosterFacts.leaveBase",
  leave_settlement_basis: "rosterFacts.leaveBasis",
  work_arrangement: "empCard.f.workForm",
  qualifications: "rosterFacts.qualifications",
  severance_interim_date: "rosterFacts.severanceInterim",
  id_type: "facts.idType",
  careers: "empRec.career",
  exit_reason: "exit.field.reason",
  emergency_contacts: "empCard.f.emergency",
  photo: "empCard.f.photo",
};

/** Human-readable label for a field recorded in the employee corrections ledger. */
export function correctionFieldLabel(field: string): string {
  const key = CORRECTION_FIELD_KEYS[field];
  return key && isMessageId(key) ? t(key as MessageId) : field;
}

/** What a row changed, from old to new, or the new value alone where the old one was not sent; a pay whose amounts the server kept back says which right shows them. */
export function correctionChange(x: { field: string; before?: unknown; after?: unknown }, title?: (id: string | null | undefined) => string | undefined): string {
  if ((x.field === "base_pay" || x.field === "pay_unit") && x.before == null && x.after == null) return t("facts.pay.withheld");
  const to = correctionValueText(x.field, x.after, title);
  return x.before === undefined ? to : t("empCard.spine.arrow", { from: correctionValueText(x.field, x.before, title), to });
}

/** Human-readable value for a before/after snapshot in the employee corrections ledger. */
export function correctionValueText(
  field: string,
  v: unknown,
  title?: (id: string | null | undefined) => string | undefined,
): string {
  if (v == null || v === "") return "—";
  if (Array.isArray(v) && v.length === 0) return t("empCard.none");
  if (Array.isArray(v) && v.every((x) => typeof x === "string")) return v.join(", ");
  if (field === "address" && typeof v === "object") return fullAddress(v as Schemas["KrAddress"]);
  if (field === "careers" && Array.isArray(v)) return (v as Schemas["EmployeeCareer"][]).map((x) => `${x.employer_name} ${[x.from, x.to].filter(Boolean).join(" ~ ")}`).join(", ");
  if (field === "emergency_contacts" && Array.isArray(v)) return (v as Schemas["EmergencyContact"][]).map((x) => `${t(`empCard.relation.${x.relation}`)} ${x.name} ${phoneDisplay(x.phone)}`).join(", ");
  if (typeof v === "object") return JSON.stringify(v);
  const raw = String(v);
  if (isMasked(raw)) return raw;
  if (
    field === "grade_id" ||
    field === "job_title_id" ||
    field === "position_kind_id" ||
    field === "job_id" ||
    field === "job_family_id"
  ) {
    return title?.(raw) ?? raw;
  }
  if (
    field === "birth_date" ||
    field === "exit_date" ||
    field === "probation_end_date" ||
    field === "contract_end_date" ||
    field === "group_service_start_date" ||
    field === "residence_end_date" ||
    field === "first_hire_date" ||
    field === "leave_base_date" ||
    field === "severance_interim_date"
  ) {
    return fmtDate(raw);
  }
  if (field === "exit_reason") return reasonLabel("exit_reason", raw);
  if (field === "pay_unit") return label(PAY_UNIT, raw);
  if (field === "id_type") return label(ID_TYPE, raw);
  if (field === "photo") return t("empCard.photo.on");
  if (field === "exit_reason") return reasonLabel("exit_reason", raw);
  if (field === "sex" && (raw === "MALE" || raw === "FEMALE")) return t(`empCard.sex.${raw}`);
  if (field === "leave_settlement_basis" && (raw === "HIRE_DATE" || raw === "FISCAL_YEAR")) return t(`rosterFacts.leaveBasis.${raw}`);
  if (field === "work_arrangement" && (WORK_ARRANGEMENTS as readonly string[]).includes(raw)) return t(`attendancePatterns.kind.${raw as (typeof WORK_ARRANGEMENTS)[number]}`);
  if ((FIELDS as readonly string[]).includes(field)) return valueText(field as Field, v);
  return raw;
}
