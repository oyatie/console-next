// SPDX-License-Identifier: LicenseRef-Proprietary
export const annexHeaders = ["withholding_wage_won", "family_count", "children_8_to_20",
  "election_percent", "secondary_workplace", "local_discard_sub_ten_won"] as const;

type Column = typeof annexHeaders[number] | "table_version" | "monthly_income_tax_won" | "local_income_tax_won";

export function readTaxSource(field: (column: Column) => string, gross: number | undefined, taxable?: number) {
  const integer = (key: Column) => /^\d+$/.test(field(key)) ? Number(field(key)) : NaN;
  const bool = (key: Column) => field(key) === "true" ? true : field(key) === "false" ? false : undefined;
  const manual = ["table_version", "monthly_income_tax_won", "local_income_tax_won"] as const;
  if (manual.some(key => field(key))) {
    const [version, income, local] = [field("table_version"), integer("monthly_income_tax_won"), integer("local_income_tax_won")] as const;
    if (annexHeaders.some(key => field(key)) || !version || [...version].length > 120
      || !Number.isSafeInteger(income) || !Number.isSafeInteger(local)) return null;
    return { nts_tax_row: { table_version: version, monthly_income_tax_won: income, local_income_tax_won: local } };
  }
  const wage = integer("withholding_wage_won");
  const family = integer("family_count");
  const children = integer("children_8_to_20");
  const percent = integer("election_percent");
  const secondary = bool("secondary_workplace");
  const discard = bool("local_discard_sub_ten_won");
  if (![wage, family, children].every(Number.isSafeInteger) || wage > (taxable ?? gross ?? Number.MAX_SAFE_INTEGER) || family < 1
    || family > 4294967295 || children >= family || (percent !== 80 && percent !== 100 && percent !== 120)
    || secondary === undefined || discard === undefined) return null;
  return { resident_monthly_annex: { withholding_wage_won: wage, family_count: family, children_8_to_20: children,
    election_percent: percent, secondary_workplace: secondary, local_discard_sub_ten_won: discard } } as const;
}
