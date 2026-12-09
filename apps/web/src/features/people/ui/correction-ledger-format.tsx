// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t, type MessageId } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { FIELDS, type Field } from "../domain/corrections";
import { valueText } from "../present";

const CORRECTION_FIELD_KEYS: Record<string, string> = {
  name: "empCard.f.name",
  name_en: "empCard.f.nameEn",
  name_hanja: "empCard.f.nameAlt",
  phone: "empCard.f.phone",
  hire_date: "empCard.f.hire",
  exit_date: "roster.col.lastDay",
  birth_date: "empCard.f.birth",
  sex: "empCard.f.sex",
  address: "empCard.f.address",
  work_email: "empCard.f.workEmail",
  personal_email: "empCard.f.personalEmail",
  nationality: "empCard.f.nationality",
  register_note: "empCard.f.registerNote",
  employment_type: "empCard.f.type",
  base_pay: "people.field.basePay",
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
};

/** Human-readable label for a field recorded in the employee corrections ledger. */
export function correctionFieldLabel(field: string): string {
  const key = CORRECTION_FIELD_KEYS[field];
  return key && isMessageId(key) ? t(key as MessageId) : field;
}

/** Human-readable value for a before/after snapshot in the employee corrections ledger. */
export function correctionValueText(
  field: string,
  v: unknown,
  title?: (id: string | null | undefined) => string | undefined,
): string {
  if (v == null || v === "") return "—";
  if (typeof v === "object") return JSON.stringify(v);
  const raw = String(v);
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
    field === "group_service_start_date"
  ) {
    return fmtDate(raw);
  }
  if (field === "sex" && (raw === "MALE" || raw === "FEMALE")) return t(`empCard.sex.${raw}`);
  if ((FIELDS as readonly string[]).includes(field)) return valueText(field as Field, v);
  return raw;
}
