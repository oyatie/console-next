// SPDX-License-Identifier: LicenseRef-Proprietary
// Leave days are exact micro-days (millionths of a day) end to end. The server sends canonical decimal
// strings with up to six decimals ("15.000000"); nothing here goes through a float.

export const MICRO_PER_DAY = 1_000_000;

/** A canonical leave decimal as micro-days, or null for a missing or malformed value (never coerced to zero). */
export function parseLeaveUnits(raw: string | null | undefined): number | null {
  const m = raw == null ? null : /^(-?)(\d{1,9})(?:\.(\d{1,6}))?$/.exec(raw.trim());
  if (!m) return null;
  const micro = Number(m[2]) * MICRO_PER_DAY + Number((m[3] ?? "").padEnd(6, "0"));
  return m[1] && micro ? -micro : micro;
}

/** Micro-days as a day count with no trailing zeros (`15`, `5.5`, `0.125`): exact, never rounded. */
export function formatLeaveDays(micro: number): string {
  const abs = Math.abs(micro);
  const fraction = String(abs % MICRO_PER_DAY).padStart(6, "0").replace(/0+$/, "");
  return `${micro < 0 ? "-" : ""}${Math.floor(abs / MICRO_PER_DAY)}${fraction ? `.${fraction}` : ""}`;
}

/**
 * A canonical leave decimal for display ("15.000000" → "15"), or null when it is not one. It reads the digits as
 * they are stored, so a value past the safe range of micro-day arithmetic still shows exactly.
 */
export const leaveDaysText = (raw: string | null | undefined) => {
  const m = raw == null ? null : /^(-?)(\d+)(?:\.(\d{1,6}))?$/.exec(raw.trim());
  if (!m) return null;
  const whole = m[2]!.replace(/^0+(?=\d)/, "");
  const fraction = /^\d*[1-9]/.exec(m[3] ?? "")?.[0] ?? "";
  const sign = m[1] && (whole !== "0" || fraction) ? "-" : "";
  return `${sign}${whole}${fraction ? `.${fraction}` : ""}`;
};
