// SPDX-License-Identifier: LicenseRef-Proprietary
const buckets = ["BASE", "PREMIUM", "MEAL", "ALLOWANCE"] as const;
export type IssuedEarning = {
  kind: "issued";
  bucket: typeof buckets[number];
  codes: string[];
  timeOffsetFor?: string;
  amountWon: number;
};

type Controls = {
  basePayWon: number | null;
  overtimePayWon: number | null;
  mealAllowanceWon: number | null;
  retroAdjustmentWon: number | null;
  grossWon: number;
};

// Never partially render a damaged breakdown. Codes are unique across the
// whole employee revision, including items rounded together in one bucket.
export function readEarningItems(raw: unknown, controls: Controls): IssuedEarning[] | null {
  if (!Array.isArray(raw) || !raw.length || raw.length > 100) return null;
  const seen = new Set<string>();
  const totals = { BASE: 0, PREMIUM: 0, MEAL: 0, ALLOWANCE: 0 };
  const lines: IssuedEarning[] = [];
  let sum = 0;
  for (const value of raw) {
    if (!value || typeof value !== "object" || Array.isArray(value)) return null;
    const item = value as Record<string, unknown>;
    const bucket = buckets.find(name => name === item.bucket);
    const amountWon = item.amount_won;
    const target = item.time_offset_for;
    if (!bucket || typeof amountWon !== "number" || !Number.isSafeInteger(amountWon)
      || !Array.isArray(item.codes) || !item.codes.length || item.codes.length + seen.size > 100) return null;
    if (target === undefined ? amountWon < 0 :
      typeof target !== "string" || !target || bucket !== "BASE" || amountWon >= 0 || item.codes.length !== 1) return null;
    const codes: string[] = [];
    for (const code of item.codes) {
      if (typeof code !== "string" || !code || code.trim() !== code || [...code].length > 64
        || /\p{Cc}/u.test(code) || seen.has(code)) return null;
      seen.add(code);
      codes.push(code);
    }
    sum += amountWon;
    if (!Number.isSafeInteger(sum)) return null;
    totals[bucket] += amountWon;
    if (!Number.isSafeInteger(totals[bucket])) return null;
    lines.push({ kind: "issued", bucket, codes, amountWon,
      ...(typeof target === "string" ? { timeOffsetFor: target } : {}) });
  }
  if (lines.some(line => line.timeOffsetFor) && !coveredOffsets(lines)) return null;
  if (totals.BASE !== controls.basePayWon || totals.PREMIUM !== controls.overtimePayWon
    || totals.MEAL !== controls.mealAllowanceWon || sum + (controls.retroAdjustmentWon ?? 0) !== controls.grossWon) return null;
  return lines;
}

// Never let another allowance or base item hide a shortfall on the named item.
function coveredOffsets(lines: IssuedEarning[]) {
  const balances = new Map<string, number>();
  let positive = 0;
  for (const line of lines) {
    if (line.bucket !== "BASE") continue;
    const [code] = line.codes;
    if (!code || line.codes.length !== 1) return false;
    if (!line.timeOffsetFor) {
      positive += line.amountWon;
      if (!Number.isSafeInteger(positive)) return false;
      balances.set(code, line.amountWon);
    }
  }
  for (const { timeOffsetFor: target, amountWon } of lines) {
    if (!target) continue;
    const value = balances.get(target);
    if (value === undefined || value + amountWon < 0) return false;
    balances.set(target, value + amountWon);
  }
  return true;
}
