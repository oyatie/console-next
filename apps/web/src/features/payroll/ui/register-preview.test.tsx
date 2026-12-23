// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeAll, expect, test } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { parseWageSheet, sourceHeaders } from "../domain/wage-source-sheet";
import { RunWageSources } from "./run-wage-sources";

beforeAll(async () => { await Promise.all([loadCatalog("ko"), loadCatalog("en")]); });
afterEach(() => i18n.set("ko"));

const source = {
  employee_id: "00000000-0000-4000-8000-000000000123", expected_revision: "0", source_ref: "PRIVATE-REFERENCE",
  table_version: "fixture", monthly_income_tax_won: "100", local_income_tax_won: "10",
  earning_code: "fixed", earning_bucket: "BASE", rate_won: "2000000", supplement_won: "0", rate_divisor: "1",
  earning_units: "1", earning_factor: "1", item_rounding: "EXACT", subtotal_rounding: "EXACT",
};
const other = { ...source, employee_id: "00000000-0000-4000-8000-000000000124" };
const control = { expected_gross_won: "2000000", expected_deductions_won: "1100", expected_net_won: "1998900" };
const columns = {
  expected_national_pension_won: "1000", expected_health_insurance_won: "0", expected_long_term_care_won: "0",
  expected_employment_insurance_won: "0", expected_income_tax_won: "100", expected_local_income_tax_won: "10",
  expected_provisional_settlement_won: "-30", expected_other_deductions_won: "20",
};

function preview(...records: Record<string, string>[]) {
  const csv = [sourceHeaders, ...records.map(row => sourceHeaders.map(key => row[key] ?? ""))]
    .map(cells => cells.join(",")).join("\n");
  const parsed = parseWageSheet(csv);
  if ("invalidRow" in parsed) throw new Error("invalid fixture row " + parsed.invalidRow);
  return renderToStaticMarkup(<RunWageSources selection={parsed} lines={[]} onChange={() => {}} />);
}

test.each(["ko", "en"] as const)("expected amounts count employees once and preserve signed deductions in %s", locale => {
  i18n.set(locale);
  const first = { ...source, ...control, ...columns };
  const html = preview(first, { ...first, earning_code: "supplement", rate_won: "0" }, { ...other, ...control, ...columns });
  expect(html).toContain(t("payrollRun.source.fileTotals"));
  expect(html).toContain("4,000,000");
  expect(html).toContain("3,997,800");
  expect(html).toContain("2,200");
  expect(html).toContain(t("payrollRun.source.splitTotals"));
  expect(html).toContain("-60");
  expect(html).toContain(t("payrollRun.source.otherDeductions"));
  expect(html).not.toContain(source.employee_id);
  expect(html).not.toContain(source.source_ref);
});

test("missing controls hide partial sums and explicit zero remains visible", () => {
  i18n.set("en");
  const first = { ...source, ...control, ...columns };
  const partial = preview(first, other);
  expect(partial).toContain(t("payrollRun.source.missingRegister"));
  expect(partial).toContain(t("payroll.run.personCount", { count: 1 }));
  expect(partial).not.toContain("2,000,000");
  expect(partial).not.toContain(t("payrollRun.source.splitTotals"));
  const incomplete = preview(first, { ...other, ...control });
  expect(incomplete).toContain("4,000,000");
  expect(incomplete).toContain(t("payrollRun.source.missingSplit"));
  expect(incomplete).not.toContain(t("payrollRun.source.splitTotals"));
  expect(incomplete).not.toContain("-30");
  expect(preview(source)).toContain(t("payrollRun.source.missingRegister"));
  expect(preview({ ...source, expected_gross_won: "0", expected_deductions_won: "0", expected_net_won: "0" }))
    .toContain(t("payrollRun.source.fileTotals"));
});

test("the upload shows figures, never a standing banner", () => {
  for (const row of [source, { ...source, ...control }, { ...source, ...control, ...columns }]) {
    expect(preview(row)).not.toMatch(/role="(?:status|note|alert)"|data-tone/);
  }
});

test("file totals retain every won past the safe integer limit", () => {
  const large = { expected_gross_won: "9007199254740991", expected_deductions_won: "0", expected_net_won: "9007199254740991" };
  const html = preview({ ...source, ...large }, { ...other, ...control });
  expect(html).toContain("9,007,199,256,740,991");
  expect(html).toContain("9,007,199,256,739,891");
});
