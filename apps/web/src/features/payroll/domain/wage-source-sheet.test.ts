// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { parseWageSheet, sourceHeaders } from "./wage-source-sheet";

const row = ['00000000-0000-4000-8000-000000000201', '0031', '0', '"PAY, JUNE"', '3000000', 'NTS-V1', '74350', '7430', '2800000', '', '200000', '', ''];
const sheet = (...rows: string[][]) => "\uFEFF" + [sourceHeaders, ...rows].map(c => c.join(",")).join("\r\n");
test("quoted references, employee number padding and blank amounts survive the CSV import", () => {
  const result = parseWageSheet(sheet(row));
  expect(result).toMatchObject({ rows: [{ employee_number: "0031", expected_revision: 0, source_ref: "PAY, JUNE",
    payroll: { base_pay_won: 2800000, meal_allowance_won: 200000, nts_tax_row: { local_income_tax_won: 7430 } } }] });
  if ("rows" in result) expect(result.rows[0]!.payroll).not.toHaveProperty("overtime_pay_won");
});
test("a repeated employee or malformed amount invalidates the whole sheet", () => {
  expect(parseWageSheet(sheet(row, row))).toEqual({ invalidRow: 3 });
  for (const amount of ["N/A", "2.50", "-1", "9007199254740992", "3000001"]) {
    const cells = [...row];
    cells[8] = amount;
    expect(parseWageSheet(sheet(cells))).toEqual({ invalidRow: 2 });
  }
});

test("multiple work intervals share a wage row only when its source and pay figures agree", () => {
  const entry = "00000000-0000-4000-8000-000000000202";
  const evidence = "00000000-0000-4000-8000-000000000203";
  const item = (date: string, source = row) => [...source, "3000000", date, "1080", "1140", entry, "DECISION", evidence, "OVERTIME", "50000", "50000"];
  const first = item("2026-06-02");
  const second = item("2026-06-03");
  const parsed = parseWageSheet(sheet(first, second));
  expect(parsed).toMatchObject({ rows: [{ reconciliation: { items: [
    { work: { work_date: "2026-06-02", evidence_id: evidence } }, { work: { work_date: "2026-06-03", entry_id: entry } },
  ] } }] });
  const kind = (value: string) => parseWageSheet(sheet(first.map(cell => cell === "DECISION" ? value : cell)));
  expect(kind("SCHEDULE")).toMatchObject({ rows: [{ reconciliation: { items: [{ work: { evidence_kind: "SCHEDULE" } }] } }] });
  expect(kind("PLAN")).toEqual({ invalidRow: 2 });
  const revised = [...row];
  revised[3] = "OTHER-SOURCE";
  expect(parseWageSheet(sheet(first, item("2026-06-03", revised)))).toEqual({ invalidRow: 3 });
  expect(parseWageSheet(sheet(first, [...row, "3000000"]))).toEqual({ invalidRow: 3 });
});

test("resident monthly declarations and verified amounts are distinct source methods", () => {
  const data: Record<string, string> = {
    employee_id: row[0]!, expected_revision: "0", source_ref: "DECLARATION-1", monthly_gross_pay_won: "3000000",
    withholding_wage_won: "3000000", family_count: "3", children_8_to_20: "1", election_percent: "100",
    secondary_workplace: "false", local_discard_sub_ten_won: "true",
  };
  const parsed = (changes: Record<string, string>) => parseWageSheet(sheet(sourceHeaders.map(k => ({ ...data, ...changes })[k] ?? "")));
  expect(parsed({})).toMatchObject({ rows: [{ payroll: { resident_monthly_annex: { family_count: 3, children_8_to_20: 1, secondary_workplace: false } } }] });
  const invalid: Record<string, string>[] = [{ family_count: "0" }, { children_8_to_20: "3" }, { secondary_workplace: "" },
    { monthly_income_tax_won: "0" }, { taxable_won: "2999999" }, { election_percent: "99" }];
  for (const changes of invalid) {
    expect(parsed(changes)).toEqual({ invalidRow: 2 });
  }
});

test("employer assessment parsing requires evidence and the fields for each chosen method", () => {
  const data: Record<string,string> = { employee_id: row[0]!, expected_revision: "0", source_ref: "WAGES",
    monthly_gross_pay_won: "3000000", table_version:"reviewed", monthly_income_tax_won:"74350",local_income_tax_won:"7430",
    legal_entity_id:"00000000-0000-4000-8000-000000000202", workplace_id:"00000000-0000-4000-8000-000000000203",
    insurance_assessment_month:"2026-06",insurance_evidence_ref:"AGENCY",stabilization_method:"AGENCY_AMOUNT",stabilization_agency_won:"13500",
    accident_method:"PUBLISHED",accident_base_won:"3000000",accident_industry_code:"000",accident_commuting_covered:"false" };
  const parsed = (changes: Record<string,string>) => parseWageSheet(sheet(sourceHeaders.map(k => ({...data,...changes})[k] ?? "")));
  expect(parsed({})).toMatchObject({rows:[{payroll:{employer_insurance:{workers_compensation:{industry_code:"000",commuting_covered:false},
    employment_stabilization:{assessed_amount_won:13500}}}}]});
  // The server owns which years its schedule is qualified for; the sheet only checks the month is well formed.
  for (const month of ["2027-01", "2028-12"]) {
    expect(parsed({insurance_assessment_month:month})).toMatchObject({rows:[{payroll:{employer_insurance:{assessment_month:month}}}]});
  }
  const invalid:Record<string,string>[]=[{insurance_evidence_ref:""},{accident_commuting_covered:""},{accident_industry_code:"999"},
    {accident_method:"INDIVIDUAL"},{stabilization_method:"EXEMPT"},{insurance_assessment_month:"2027-13"},
    {insurance_assessment_month:"2027-1"},{insurance_assessment_month:"27-01"}];
  for(const change of invalid) expect(parsed(change)).toEqual({invalidRow:2});
});
