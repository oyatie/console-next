// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";

export type NumberVariant = "integer" | "decimal" | "money";

type ParsedNumber = {
  canonical: string;
  numeric: number | null;
  valid: boolean;
};

const FULLWIDTH_DIGITS = /[０-９]/g;

/** Converts full-width numerals and strips grouping commas, outer whitespace, and currency marks. A gap between digits stays: those are two cells. */
export function normalizeNumericInput(raw: string): string {
  const ascii = raw
    .replace(FULLWIDTH_DIGITS, (ch) => String.fromCharCode(ch.charCodeAt(0) - 0xfee0))
    .replace(/[－−]/g, "-")
    .replace(/．/g, ".");
  return ascii.replace(/[,₩]|(?<!\d)\s+|\s+(?!\d)/g, "");
}

/** Parses user or canonical text according to the numeric variant without introducing floats for integers or money. */
export function parseNumberText(raw: string, variant: NumberVariant): ParsedNumber {
  const text = normalizeNumericInput(raw);
  // A sheet shows a whole amount with zero decimals too.
  const canonical = variant === "decimal" ? text : text.replace(/^(-?\d+)\.0+$/, "$1");
  if (canonical === "") return { canonical: "", numeric: null, valid: true };
  if (variant === "integer" || variant === "money") {
    if (!/^-?\d+$/.test(canonical)) return { canonical, numeric: null, valid: false };
    const numeric = Number(canonical);
    if (!Number.isSafeInteger(numeric)) return { canonical, numeric: null, valid: false };
    return { canonical, numeric, valid: true };
  }
  if (!/^-?(?:\d+(?:\.\d*)?|\.\d+)$/.test(canonical)) return { canonical, numeric: null, valid: false };
  const numeric = Number(canonical);
  if (!Number.isFinite(numeric)) return { canonical, numeric: null, valid: false };
  return { canonical, numeric, valid: true };
}

/** What a field for whole numbers keeps of typed or pasted text: its plain digits, or `was` when the text is no whole number. */
export function typedWhole(raw: string, was: string): string {
  const { suffix = "" } = krwAffix(t("format.krw", { amount: 0 }));
  const text = raw.trimEnd();
  const { canonical, valid } = parseNumberText(suffix && text.endsWith(suffix) ? text.slice(0, -suffix.length) : text, "money");
  return valid && !canonical.startsWith("-") ? canonical : was;
}

/** Converts a controlled or default value prop into a canonical numeric string. */
export function valueToCanonical(value: number | string | null | undefined): string {
  if (value == null) return "";
  if (typeof value === "number") return Number.isFinite(value) ? String(value) : "";
  return normalizeNumericInput(value);
}

/** Formats a canonical numeric string for at-rest display, preserving decimal precision and avoiding toLocaleString. */
export function formatNumberDisplay(
  canonical: string,
  variant: NumberVariant,
  useGrouping: boolean,
): string {
  if (canonical === "") return "";
  const parsed = parseNumberText(canonical, variant);
  if (!parsed.valid || parsed.numeric === null) return canonical;
  if (!useGrouping) return canonical;
  const negative = canonical.startsWith("-");
  const unsigned = negative ? canonical.slice(1) : canonical;
  const dot = unsigned.indexOf(".");
  const intText = dot >= 0 ? unsigned.slice(0, dot) || "0" : unsigned;
  const fracText = dot >= 0 ? unsigned.slice(dot) : "";
  const intNum = Number(intText);
  if (!Number.isSafeInteger(intNum)) return canonical;
  return `${negative ? "-" : ""}${fmtNumber(intNum)}${fracText}`;
}

function stepDecimals(step: number): number {
  const text = String(step);
  const dot = text.indexOf(".");
  return dot >= 0 ? text.length - dot - 1 : 0;
}

/** Computes the next stepped value for keyboard ArrowUp/ArrowDown/PageUp/PageDown, clamped to bounds. */
export function stepNumericValue(
  current: number | null,
  direction: number,
  opts: { variant: NumberVariant; min?: number; max?: number; step?: number | "any" },
): number {
  const stepSize = typeof opts.step === "number" && Number.isFinite(opts.step) && opts.step > 0 ? opts.step : 1;
  const base = current ?? (opts.min !== undefined && opts.min > 0 ? opts.min : 0);
  const raw = current === null && opts.min !== undefined && opts.min > 0 && direction > 0
    ? opts.min
    : base + direction * stepSize;
  const clamped = Math.min(
    opts.max !== undefined && Number.isFinite(opts.max) ? opts.max : Infinity,
    Math.max(opts.min !== undefined && Number.isFinite(opts.min) ? opts.min : -Infinity, raw),
  );
  if (opts.variant === "integer" || opts.variant === "money") return Math.round(clamped);
  const places = Math.max(stepDecimals(stepSize), current !== null ? stepDecimals(current) : 0);
  return Number(clamped.toFixed(Math.min(places, 8)));
}

/** Evaluates constraint validation problems for native form validity parity. */
export function validationProblem(
  canonical: string,
  opts: { variant: NumberVariant; min?: number; max?: number },
): "badInput" | "moneyFraction" | "rangeUnderflow" | "rangeOverflow" | null {
  if (canonical === "") return null;
  const parsed = parseNumberText(canonical, opts.variant);
  // KRW has no unit below the won, so a readable decimal is refused for that reason rather than as unreadable.
  if (!parsed.valid && opts.variant === "money" && canonical.includes(".") && parseNumberText(canonical, "decimal").valid) return "moneyFraction";
  if (!parsed.valid || parsed.numeric === null) return "badInput";
  if (opts.min !== undefined && Number.isFinite(opts.min) && parsed.numeric < opts.min) return "rangeUnderflow";
  if (opts.max !== undefined && Number.isFinite(opts.max) && parsed.numeric > opts.max) return "rangeOverflow";
  return null;
}

/** Extracts locale-aware KRW prefix or suffix from a formatted zero sample (e.g. `format.krw`). */
export function krwAffix(formattedZero: string): { prefix?: string; suffix?: string } {
  const zeroAt = formattedZero.indexOf("0");
  if (zeroAt < 0) return { suffix: "KRW" };
  const prefix = formattedZero.slice(0, zeroAt).trim();
  const suffix = formattedZero.slice(zeroAt + 1).trim();
  return {
    prefix: prefix || undefined,
    suffix: suffix || undefined,
  };
}
