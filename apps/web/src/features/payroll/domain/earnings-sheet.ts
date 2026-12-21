// SPDX-License-Identifier: LicenseRef-Proprietary
import type { WageSource } from "./wage-source-sheet";

export const earningHeaders = ["earning_code", "earning_bucket", "rate_won", "supplement_won",
  "rate_divisor", "earning_units", "earning_factor", "item_rounding", "subtotal_rounding"] as const;

type Earnings = NonNullable<WageSource["payroll"]["earnings"]>;
type Item = Earnings["items"][number];
type Column = typeof earningHeaders[number] | "earning_units_divisor" | "time_offset_for";

const roundings: readonly Earnings["subtotal_rounding"][] = [
  "EXACT", "NEAREST_WON", "UP_WON", "DOWN_WON", "NEAREST_TEN", "UP_TEN", "DOWN_TEN",
];
const buckets: readonly Item["bucket"][] = ["BASE", "PREMIUM", "MEAL", "ALLOWANCE"];

// Scale the decimal text before conversion. A fractional digit beyond the
// supported precision is a source error, never an instruction to round.
function scaled(text: string, digits: number) {
  if (!/^\d+(?:\.\d+)?$/.test(text) || (!digits && text.includes("."))) return NaN;
  const [whole, fraction = ""] = text.split(".");
  if (fraction.length > digits) return NaN;
  return Number(whole + fraction.padEnd(digits, "0"));
}

export function readEarning(field: (key: Column) => string): Earnings | false | undefined {
  const quantityDivisor = field("earning_units_divisor");
  const target = field("time_offset_for");
  if (earningHeaders.every(key => !field(key))) return quantityDivisor || target ? false : undefined;
  const units_divisor = quantityDivisor ? scaled(quantityDivisor, 0) : 1;
  const code = field("earning_code");
  const bucket = buckets.find(value => value === field("earning_bucket"));
  const rounding = roundings.find(value => value === field("item_rounding"));
  const subtotal_rounding = roundings.find(value => value === field("subtotal_rounding"));
  const rate_won = scaled(field("rate_won"), 0);
  const supplement_won = scaled(field("supplement_won"), 0);
  const divisor = scaled(field("rate_divisor"), 0);
  const units_micros = scaled(field("earning_units"), 6);
  const factor_bps = scaled(field("earning_factor"), 4);
  if (!code || [...code].length > 64 || /\p{Cc}/u.test(code) || !bucket || !rounding || !subtotal_rounding
    || ![rate_won, supplement_won, divisor, units_micros, units_divisor, factor_bps].every(Number.isSafeInteger)
    || units_divisor < 1 || units_divisor > 4294967295
    || divisor < 1 || divisor > 4294967295 || factor_bps < 1 || factor_bps > 4294967295) return false;
  if (target && (target === code || bucket !== "BASE" || !units_micros || factor_bps !== 10000)) return false;
  return { subtotal_rounding, items: [{ code, bucket, rate_won, supplement_won, divisor, units_micros,
    ...(target ? { time_offset_for: target } : {}),
    ...(units_divisor === 1 ? {} : { units_divisor }), factor_bps, rounding }] };
}

// Repeated rows may contribute another earning or another interval. Never
// overwrite one row's controls or repeat the previous earning for each interval.
export function mergeSource(prior: WageSource, row: WageSource): boolean {
  const { earnings: existing, ...previous } = prior.payroll;
  const { earnings: next, ...current } = row.payroll;
  if (prior.source_ref !== row.source_ref || prior.employee_number !== row.employee_number
    || prior.expected_revision !== row.expected_revision || JSON.stringify(previous) !== JSON.stringify(current)
    || prior.reconciliation?.imported_gross_won !== row.reconciliation?.imported_gross_won) return false;
  if (next && existing) {
    if (existing.subtotal_rounding !== next.subtotal_rounding || existing.items.length >= 100
      || existing.items.some(item => item.code === next.items[0]?.code)) return false;
    existing.items.push(...next.items);
  } else if (next || !row.reconciliation?.items.length || (!existing && !prior.reconciliation?.items.length)) {
    return false;
  }
  if (prior.reconciliation && row.reconciliation) prior.reconciliation.items.push(...row.reconciliation.items);
  return true;
}
