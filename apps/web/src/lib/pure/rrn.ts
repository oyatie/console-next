// SPDX-License-Identifier: LicenseRef-Proprietary
// A registration number as the roster importer reads it, shared by the import's web sheet and the register sheet, so
// neither is stricter than the server. Pure.

export const daysIn = (year: number, month: number) => new Date(Date.UTC(year, month, 0)).getUTCDate();
export const halfWidth = (s: string) => s.replace(/[\uFF01-\uFF5E]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xfee0)).replace(/\u3000/g, " ");
/** A number cell as the importer reads it: full-width characters as ASCII, whitespace dropped, Unicode dashes as `-`. */
export const numberText = (s: string) => halfWidth(s).replace(/\p{White_Space}/gu, "").replace(/[\u2010-\u2015\u2212\uFE58\uFE63]/g, "-");

/** A whole number Excel stripped the leading zero from: 11 or 12 digits of a 2000s birth date (the importer's rule). */
function strippedZero(whole: string) {
  if (!/^[1-9]\d{10,11}$/.test(whole)) return false;
  const p = whole.padStart(13, "0");
  const [month, day] = [Number(p.slice(2, 4)), Number(p.slice(4, 6))];
  return "3478".includes(p[6]!) && month >= 1 && month <= 12 && day >= 1 && day <= daysIn(2000 + Number(p.slice(0, 2)), month);
}

/** The 13 digits of a registration number the importer would read, or null: its shape and a real birth date. */
export function parseRrn(text: string): string | null {
  const read = numberText(text);
  const whole = read.endsWith(".0") ? read.slice(0, -2) : read;
  const dash = whole.indexOf("-");
  const d = strippedZero(whole) ? whole.padStart(13, "0") : dash >= 0 ? whole.slice(0, dash) + whole.slice(dash + 1) : whole.length === 13 ? whole : "";
  if (!/^\d{13}$/.test(d)) return null;
  const century = "1256".includes(d[6]!) ? 1900 : "3478".includes(d[6]!) ? 2000 : 0;
  const [month, day] = [Number(d.slice(2, 4)), Number(d.slice(4, 6))];
  return century && month >= 1 && month <= 12 && day >= 1 && day <= daysIn(century + Number(d.slice(0, 2)), month) ? d : null;
}

/** The Ministry of Justice check digit an alien or domestic-residence number (7th digit 5–8) must carry. */
function passesAlienCheck(d: string) {
  const sum = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5].reduce((n, w, i) => n + w * Number(d[i]), 0);
  return Number(d[12]) === ((11 - (sum % 11)) % 10 + 2) % 10;
}

/** Why the importer refuses a registration number; citizen numbers (7th digit 1–4) carry no check digit since 2020. */
export function rrnProblem(text: string): "rrn_invalid" | "rrn_mod11_invalid" | null {
  const d = parseRrn(text);
  if (!d) return "rrn_invalid";
  return Number(d[6]) >= 5 && !passesAlienCheck(d) ? "rrn_mod11_invalid" : null;
}
