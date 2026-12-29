// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtKrw, fmtNumber } from "@console/i18n/format";

const FULLWIDTH_DIGITS = /[０-９]/g;

/**
 * Converts full-width numerals and strips the outer whitespace, one leading currency mark and grouping commas. A gap or a
 * second currency mark inside stays, so two cells never become one number; so does a comma that marks decimals.
 */
export function normalizeNumericInput(raw: string): string {
  const ascii = raw
    .replace(FULLWIDTH_DIGITS, (ch) => String.fromCharCode(ch.charCodeAt(0) - 0xfee0))
    .replace(/[－−]/g, "-")
    .replace(/．/g, ".")
    .replace(/，/g, ",")
    .trim()
    .replace(/^(-?)\s*(?:[₩￦\\]|KRW)\s*/i, "$1")
    // Two steps: whitespace before a word that is not there makes one expression slow on a long gap.
    .replace(/KRW$/i, "")
    .trimEnd();
  return /^-?\d{4,},\d{1,2}$/.test(ascii) ? ascii : ascii.replace(/,/g, "");
}

/** What a box keeps of a typed or pasted whole amount: its digits, or the text as it stands until it reads as digits alone. */
export function typedWhole(raw: string): string {
  const won = t("format.krw", { amount: 0 }).replace("0", "").trim();
  const text = raw.trimEnd();
  const digits = normalizeNumericInput(won && text.endsWith(won) ? text.slice(0, -won.length) : text);
  return /^\d*$/.test(digits) ? digits : raw;
}

/** The whole amount a text stands for, or null when it stands for none. A sheet shows a whole amount with zero decimals too. */
export function wholeOf(text: string): number | null {
  const digits = normalizeNumericInput(text).replace(/^(\d+)\.0+$/, "$1");
  return /^\d+$/.test(digits) && Number.isSafeInteger(Number(digits)) ? Number(digits) : null;
}

/** The text in its box: grouped once it is digits alone, otherwise as typed. */
export const wholeText = (text: string): string => (/^\d+$/.test(text) && wholeOf(text) !== null ? fmtNumber(Number(text)) : text);

/** What is wrong with the text of a whole amount, or nothing; an empty box is the form's own matter. */
export const wholeProblem = (text: string): string | undefined =>
  text === "" || wholeOf(text) !== null ? undefined : t(/^\d*\.\d*$/.test(normalizeNumericInput(text)) ? "uiField.moneyFraction" : "uiField.badInput");

/** The question about an amount at least five times the one on record: a zero too many, on a pay cut by up to half too. */
export function farAbove(text: string, recorded: string): string | undefined {
  const typed = wholeOf(text), now = wholeOf(recorded);
  return typed !== null && now && typed >= now * 5 ? t("uiField.farAbove", { now: fmtKrw(String(now)), typed: fmtKrw(String(typed)) }) : undefined;
}
