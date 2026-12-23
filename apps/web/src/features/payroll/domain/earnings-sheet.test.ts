// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { parseWageSheet, sourceHeaders } from "./wage-source-sheet";

const data: Record<string, string> = {
  employee_id: "00000000-0000-4000-8000-000000000201", employee_number: "0001", expected_revision: "0",
  source_ref: "APPROVED-TERMS", table_version: "NTS-V1", monthly_income_tax_won: "74000", local_income_tax_won: "7400",
  earning_code: "base", earning_bucket: "BASE", rate_won: "13000", supplement_won: "0", rate_divisor: "1",
  earning_units: "154.125", earning_factor: "1", item_rounding: "EXACT", subtotal_rounding: "NEAREST_WON",
};
function sheet(...rows: Record<string, string>[]) {
  return [sourceHeaders, ...rows.map(row => sourceHeaders.map(key => row[key] ?? ""))].map(cells => cells.join(",")).join("\n");
}
const other = { ...data, earning_code: "night", earning_bucket: "PREMIUM", earning_units: "0.000001",
  earning_factor: "1.2501", supplement_won: "200000", rate_divisor: "209", item_rounding: "UP_TEN" };

test("hourly earnings retain decimal digits, supplements and source order without inventing a gross", () => {
  const result = parseWageSheet(sheet(data, other));
  expect(result).toMatchObject({ rows: [{ employee_number: "0001", payroll: { earnings: {
    subtotal_rounding: "NEAREST_WON", items: [
      { code: "base", bucket: "BASE", units_micros: 154125000, factor_bps: 10000, rounding: "EXACT" },
      { code: "night", bucket: "PREMIUM", units_micros: 1, factor_bps: 12501, supplement_won: 200000, divisor: 209, rounding: "UP_TEN" },
    ],
  } } }] });
  if ("rows" in result) expect(result.rows[0]!.payroll).not.toHaveProperty("monthly_gross_pay_won");
});

test("a checked gross remains a control total and cannot differ between items", () => {
  const row = { ...data, monthly_gross_pay_won: "2004210" };
  const next = { ...other, monthly_gross_pay_won: "2004210" };
  expect(parseWageSheet(sheet(row, next))).toMatchObject({ rows: [{ payroll: { monthly_gross_pay_won: 2004210 } }] });
  expect(parseWageSheet(sheet(row, other))).toEqual({ invalidRow: 3 });
});

test("malformed decimals, duplicate codes, missing terms and mismatched controls fail the entire sheet", () => {
  const cases: Record<string, string>[] = [
    { earning_units: ".5" }, { earning_units: "1.0000001" }, { earning_units: "1e3" },
    { earning_factor: "1.00001" }, { earning_factor: "0" }, { earning_factor: "429496.7296" },
    { rate_won: "-1" }, { rate_won: "9007199254740992" }, { supplement_won: "" },
    { rate_divisor: "0" }, { rate_divisor: "1.0" }, { earning_bucket: "DEDUCTION" },
    { earning_code: "base" }, { earning_code: "" }, { earning_code: "x".repeat(65) },
    { item_rounding: "" }, { subtotal_rounding: "DOWN_WON" }, { expected_revision: "2" },
    { employee_number: "1" }, { source_ref: "NEW" }, { monthly_income_tax_won: "0" },
  ];
  for (const patch of cases) expect(parseWageSheet(sheet(data, { ...other, ...patch }))).toEqual({ invalidRow: 3 });
  const tooMany = Array.from({ length: 101 }, (_, i) => ({ ...data, earning_code: String(i) }));
  expect(parseWageSheet(sheet(...tooMany))).toEqual({ invalidRow: 102 });
});

test("old templates with employer assessment columns are still valid", () => {
  const headers = sourceHeaders.slice(0, sourceHeaders.indexOf("earning_code"));
  const row: Record<string, string> = { ...data, monthly_gross_pay_won: "2000000" };
  expect(parseWageSheet([headers.join(","), headers.map(key => row[key] ?? "").join(",")].join("\n")))
    .toMatchObject({ rows: [{ payroll: { monthly_gross_pay_won: 2000000 } }] });
});

test("the register check requires three whole-won controls that agree across every item", () => {
  const expected = { expected_gross_won: "3000000", expected_deductions_won: "350001", expected_net_won: "2649999" };
  const checked = { ...data, ...expected };
  expect(parseWageSheet(sheet(checked, { ...other, ...expected }))).toMatchObject({
    rows: [{ payroll: { expected_register: { gross_won: 3000000, deductions_won: 350001, net_won: 2649999 } } }],
  });
  expect(parseWageSheet(sheet(checked, other))).toEqual({ invalidRow: 3 });
  for (const expected_net_won of ["", "2650000", "2649999.0", "2.649999e6", "9007199254740993"]) {
    expect(parseWageSheet(sheet({ ...checked, expected_net_won }))).toEqual({ invalidRow: 2 });
  }
});

test("register deductions are complete, exact and consistent even with refunds", () => {
  const row = { ...data, expected_gross_won: "3000000", expected_deductions_won: "1200",
    expected_net_won: "2998800", expected_income_tax_won: "200", expected_local_income_tax_won: "20",
    expected_national_pension_won: "1000", expected_health_insurance_won: "0", expected_long_term_care_won: "0",
    expected_employment_insurance_won: "0", expected_provisional_settlement_won: "-40", expected_other_deductions_won: "20" };
  expect(parseWageSheet(sheet(row))).toMatchObject({ rows: [{ payroll: { expected_register: {
    deductions: { provisional_settlement_won: -40, national_pension_won: 1000, other_deductions_won: 20 },
  } } }] });
  for (const patch of [{ expected_income_tax_won: "201" }, { expected_health_insurance_won: "" },
    { expected_provisional_settlement_won: "-40.0" }, { expected_net_won: "" },
    { expected_employment_insurance_won: "9007199254740992", expected_long_term_care_won: "-9007199254740992" }]) {
    expect(parseWageSheet(sheet({ ...row, ...patch }))).toEqual({ invalidRow: 2 });
  }
  const changed = { ...row, ...other, expected_income_tax_won: "199", expected_local_income_tax_won: "21" };
  expect(parseWageSheet(sheet(row, changed))).toEqual({ invalidRow: 3 });
  const header = sourceHeaders.slice(0, sourceHeaders.indexOf("expected_national_pension_won"));
  const legacy: Record<string, string> = row;
  const old = parseWageSheet([header.join(","), header.map(k => legacy[k] ?? "").join(",")].join("\n"));
  expect(old).toMatchObject({ rows: [{ payroll: { expected_register: { net_won: 2998800 } } }] });
});

test("a quantity can stay in minutes or days without a rounded decimal conversion", () => {
  const minute = { ...data, earning_units: "1", earning_units_divisor: "60" };
  expect(parseWageSheet(sheet(minute))).toMatchObject({ rows: [{ payroll: { earnings: {
    items: [{ units_micros: 1000000, units_divisor: 60, divisor: 1 }],
  } } }] });
  for (const earning_units_divisor of ["0", "-1", "0.1", "1.0", "1e2", "4294967296"]) {
    expect(parseWageSheet(sheet({ ...minute, earning_units_divisor }))).toEqual({ invalidRow: 2 });
  }
  const old = sourceHeaders.slice(0, sourceHeaders.indexOf("earning_units_divisor"));
  const result = parseWageSheet([old.join(","), old.map(k => data[k] ?? "").join(",")].join("\n"));
  expect(result).toEqual(parseWageSheet(sheet(data)));
  expect(result).toEqual(parseWageSheet(sheet({ ...data, earning_units_divisor: "1" })));
});

test("time adjustments require the same employee's base code and reviewed net base in either row order", () => {
  const salary = { ...data, base_pay_won: "1296750", earning_units: "100" };
  const time = { ...salary, earning_code: "time", time_offset_for: "base", earning_units: "15", earning_units_divisor: "60" };
  for (const rows of [[time, salary], [salary, time]]) {
    const result = parseWageSheet(sheet(...rows));
    expect(result).toMatchObject({ rows: [{ payroll: { base_pay_won: 1296750, earnings: {
      items: expect.arrayContaining([expect.objectContaining({ time_offset_for: "base", units_micros: 15000000, units_divisor: 60 })]),
    } } }] });
  }
  const invalid: Record<string, string>[] = [{ earning_factor: "1.5" }, { earning_units: "0" },
    { time_offset_for: "time" }, { earning_bucket: "ALLOWANCE" }, { time_offset_for: "unknown" },
    { employee_id: "00000000-0000-4000-8000-000000000202" }];
  for (const patch of invalid) {
    expect(parseWageSheet(sheet(salary, { ...time, ...patch }))).toEqual({ invalidRow: 3 });
  }
  expect(parseWageSheet(sheet(time, { ...salary, earning_bucket: "MEAL" }))).toEqual({ invalidRow: 2 });
  expect(parseWageSheet(sheet({ ...time, base_pay_won: "" }, data))).toEqual({ invalidRow: 2 });
  const prior = sourceHeaders.slice(0, sourceHeaders.indexOf("time_offset_for"));
  const record: Record<string, string> = { ...salary, earning_units_divisor: "1" };
  expect(parseWageSheet([prior.join(","), prior.map(key => record[key] ?? "").join(",")].join("\n")))
    .toEqual(parseWageSheet(sheet(salary)));
});
