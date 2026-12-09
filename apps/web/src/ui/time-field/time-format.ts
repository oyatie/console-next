// SPDX-License-Identifier: LicenseRef-Proprietary

export type ParsedTime = {
  formatted: string;
  minutes: number | null;
  valid: boolean;
};

const FULLWIDTH_DIGITS = /[０-９]/g;

/** Normalizes full-width digits and colons to ASCII characters. */
export function normalizeTimeDigits(raw: string): string {
  return raw
    .replace(FULLWIDTH_DIGITS, (ch) => String.fromCharCode(ch.charCodeAt(0) - 0xfee0))
    .replace(/：/g, ":")
    .trim();
}

/** Converts total minutes since midnight into a zero-padded 24-hour `HH:MM` string. */
export function minutesToTime(minutes: number, allow24 = false): string {
  const ceiling = allow24 ? 1440 : 1439;
  if (!Number.isInteger(minutes) || minutes < 0 || minutes > ceiling) return "";
  const hours = Math.floor(minutes / 60);
  const mins = minutes % 60;
  return `${String(hours).padStart(2, "0")}:${String(mins).padStart(2, "0")}`;
}

/** Parses flexible 24-hour clock inputs (`HH:MM`, `H:MM`, `HHMM`, `HMM`, `HH`) into minutes since midnight. */
export function timeToMinutes(raw: string, allow24 = false): number | null {
  const clean = normalizeTimeDigits(raw);
  if (!clean) return null;
  let hours: number;
  let mins: number;
  const colon = /^(\d{1,2}):(\d{2})$/.exec(clean);
  if (colon) {
    hours = Number(colon[1]);
    mins = Number(colon[2]);
  } else if (/^\d{3,4}$/.test(clean)) {
    const padded = clean.padStart(4, "0");
    hours = Number(padded.slice(0, 2));
    mins = Number(padded.slice(2, 4));
  } else if (/^\d{1,2}$/.test(clean)) {
    hours = Number(clean);
    mins = 0;
  } else {
    return null;
  }
  if (allow24 && hours === 24 && mins === 0) return 1440;
  if (hours < 0 || hours > 23 || mins < 0 || mins > 59) return null;
  return hours * 60 + mins;
}

/** Parses typed time text into canonical `HH:MM` and total minutes. */
export function parseTypedTime(raw: string, allow24 = false): ParsedTime {
  const clean = normalizeTimeDigits(raw);
  if (!clean) return { formatted: "", minutes: null, valid: true };
  const minutes = timeToMinutes(clean, allow24);
  if (minutes === null) return { formatted: clean, minutes: null, valid: false };
  return { formatted: minutesToTime(minutes, allow24), minutes, valid: true };
}

/** Steps a time value in minutes, clamped to optional `[min, max]` bounds. */
export function stepTimeMinutes(
  current: number | null,
  deltaMinutes: number,
  opts: { min?: number | null; max?: number | null; allow24?: boolean },
): number {
  const ceiling = opts.allow24 ? 1440 : 1439;
  const minBound = opts.min != null ? Math.max(0, opts.min) : 0;
  const maxBound = opts.max != null ? Math.min(ceiling, opts.max) : ceiling;
  const base = current ?? minBound;
  const next = current === null && deltaMinutes > 0 ? minBound : base + deltaMinutes;
  return Math.min(maxBound, Math.max(minBound, next));
}

/** Evaluates format and range problems for native form validity parity. */
export function timeValidationProblem(
  raw: string,
  opts: { min?: string; max?: string; allow24?: boolean },
): "badInput" | "rangeUnderflow" | "rangeOverflow" | null {
  const clean = normalizeTimeDigits(raw);
  if (!clean) return null;
  const parsed = parseTypedTime(clean, opts.allow24);
  if (!parsed.valid || parsed.minutes === null) return "badInput";
  const minMins = opts.min ? timeToMinutes(opts.min, opts.allow24) : null;
  const maxMins = opts.max ? timeToMinutes(opts.max, opts.allow24) : null;
  if (minMins !== null && parsed.minutes < minMins) return "rangeUnderflow";
  if (maxMins !== null && parsed.minutes > maxMins) return "rangeOverflow";
  return null;
}
