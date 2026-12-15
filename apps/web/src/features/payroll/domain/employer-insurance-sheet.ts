// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { uuidPattern } from "./overtime-source-sheet";

export const employerHeaders = ["legal_entity_id", "workplace_id", "insurance_assessment_month", "insurance_evidence_ref",
  "stabilization_method", "stabilization_base_won", "stabilization_class", "stabilization_agency_won",
  "accident_method", "accident_base_won", "accident_industry_code", "accident_commuting_covered",
  "accident_assigned_industry_ppm", "accident_agency_won"] as const;
type Column = typeof employerHeaders[number];
type Source = components["schemas"]["PayrollEmployerInsuranceInput"];
type Read = (key: Column) => string;

function number(s: string) {
  const n = /^\d+$/.test(s) ? Number(s) : NaN;
  return Number.isSafeInteger(n) ? n : null;
}
function employment(f: Read): Source["employment_stabilization"] | false {
  const method = f("stabilization_method"), base = f("stabilization_base_won");
  const category = f("stabilization_class"), agency = f("stabilization_agency_won");
  if (!method && !base && !category && !agency) return undefined;
  if (method === "EXEMPT" && !base && !category && !agency) return { method };
  const amount = number(agency);
  if (method === "AGENCY_AMOUNT" && amount !== null && !base && !category) return { method, assessed_amount_won: amount };
  const wage = number(base);
  if (method === "PUBLISHED" && wage !== null && !agency &&
    (category === "BELOW150" || category === "PRIORITY_SUPPORT150_PLUS" ||
    category === "NON_PRIORITY150_TO999" || category === "NON_PRIORITY1000_PLUS_OR_PUBLIC")) {
    return { method, assessment_base_won: wage, employer_class: category };
  }
  return false;
}
function accident(f: Read): Source["workers_compensation"] | false {
  const method = f("accident_method"), base = f("accident_base_won"), agency = f("accident_agency_won");
  const code = f("accident_industry_code"), commute = f("accident_commuting_covered"), rate = f("accident_assigned_industry_ppm");
  if (!base && !code && !commute && !rate) {
    if (!method && !agency) return undefined;
    if (method === "EXEMPT" && !agency) return { method };
    const amount = number(agency);
    if (method === "AGENCY_AMOUNT" && amount !== null) return { method, assessed_amount_won: amount };
  }
  const wage = number(base);
  if (agency || wage === null || !/^(000|100|103|200|202|204|206|209|210|218|219|224|226|229|300|400|500|501|510|600|700|800|901|905|907|910|911|913|OVERSEAS_DISPATCH)$/.test(code)
    || (commute !== "true" && commute !== "false")) return false;
  const fields = { assessment_base_won: wage, industry_code: code, commuting_covered: commute === "true" };
  if (method === "PUBLISHED" && !rate) return { method, ...fields };
  const ppm = number(rate);
  if (method === "INDIVIDUAL" && ppm !== null && ppm <= 4294967295) return { method, ...fields, assigned_industry_rate_ppm: ppm };
  return false;
}

export function readEmployerInsurance(f: Read): Source | undefined | false {
  const stabilization = employment(f), compensation = accident(f);
  const evidence = f("insurance_evidence_ref");
  if (stabilization === undefined && compensation === undefined && !evidence && !f("insurance_assessment_month")) return undefined;
  if (stabilization === false || compensation === false || (!stabilization && !compensation) ||
    !uuidPattern.test(f("legal_entity_id")) || !uuidPattern.test(f("workplace_id")) ||
    !/^\d{4}-(0[1-9]|1[0-2])$/.test(f("insurance_assessment_month")) || !evidence || [...evidence].length > 200) return false;
  return { legal_entity_id: f("legal_entity_id"), workplace_id: f("workplace_id"),
    assessment_month: f("insurance_assessment_month"), evidence_ref: evidence,
    ...(stabilization && { employment_stabilization: stabilization }), ...(compensation && { workers_compensation: compensation }) };
}
