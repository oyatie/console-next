// SPDX-License-Identifier: LicenseRef-Proprietary
const buckets = ["BASE", "PREMIUM", "MEAL", "ALLOWANCE"] as const;
export type IssuedEarning = {
  kind: "issued";
  bucket: typeof buckets[number];
  codes: string[];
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
    if (!bucket || typeof amountWon !== "number" || !Number.isSafeInteger(amountWon) || amountWon < 0
      || !Array.isArray(item.codes) || !item.codes.length || item.codes.length + seen.size > 100) return null;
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
    lines.push({ kind: "issued", bucket, codes, amountWon });
  }
  if (totals.BASE !== controls.basePayWon || totals.PREMIUM !== controls.overtimePayWon
    || totals.MEAL !== controls.mealAllowanceWon || sum + (controls.retroAdjustmentWon ?? 0) !== controls.grossWon) return null;
  return lines;
}
