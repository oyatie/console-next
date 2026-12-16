// SPDX-License-Identifier: LicenseRef-Proprietary
// The roster typed or pasted into the import's web sheet: how a cell reads, which cells the importer would refuse
// (its own codes and rules, never stricter, so the sheet never blocks a row the server would take), the upload the
// existing import pipeline reads, and the tab's draft, which never holds a registration number, home address, email or note. Pure.
import type { components } from "@console/api/schema";
import { tsvCell } from "../../../lib/pure/sheet-text";
import { pasteBlock } from "../../../ui/sheet-grid/paste";
import { maskedRrn } from "../../people/domain/card";
import spellings from "../../../../../../packages/i18n/src/catalogs/import-value-spellings.json" with { type: "json" };

export type Form = components["schemas"]["EmployeeImportForm"];
type FormColumn = components["schemas"]["EmployeeImportFormColumn"];
export type SheetRow = { readonly id: string; readonly cells: Readonly<Record<string, string>> };
/** The rows, the rows before each earlier edit (undo), the next row number and, once sent, each file row's sheet row. */
export type Sheet = {
  readonly rows: readonly SheetRow[]; readonly past: readonly (readonly SheetRow[])[]; readonly seq: number; readonly sent?: Readonly<Record<number, string>>;
};
export type Edit = { id: string; key: string; text: string };
export type Problem =
  | "required" | "identity_number_required" | "rrn_invalid" | "rrn_mod11_invalid" | "invalid_date" | "two_digit_year"
  | "id_type_invalid";

/** What an identity cell shows whatever it holds: the same for every number, so not even its length shows. */
export const MASK = maskedRrn();
const UNDO_STEPS = 100;
// The importer's match key: no spaces, brackets or separators, any case (never stricter than the server's).
const matchKey = (s: string) => s.replace(/[\s()[\]{}_\-/\\.·:]/g, "").toLowerCase();
// The identity types the importer reads: its codes, their aliases and the form's own words in either language.
const ID_TYPES = new Set(spellings.id_type.map(matchKey));
// The identity types that declare a pending hire whose number is not issued yet, in either language.
const NOT_ISSUED = new Set(spellings.not_issued.map(matchKey));

const daysIn = (year: number, month: number) => new Date(Date.UTC(year, month, 0)).getUTCDate();
const digits = (s: string) => /^\d+$/.test(s);
const halfWidth = (s: string) => s.replace(/[\uFF01-\uFF5E]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xfee0)).replace(/\u3000/g, " ");
/** A number cell as the importer reads it: full-width characters as ASCII, whitespace dropped, Unicode dashes as `-`. */
const numberText = (s: string) => halfWidth(s).replace(/\p{White_Space}/gu, "").replace(/[\u2010-\u2015\u2212\uFE58\uFE63]/g, "-");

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
export function rrnProblem(text: string): Problem | null {
  const d = parseRrn(text);
  if (!d) return "rrn_invalid";
  return Number(d[6]) >= 5 && !passesAlienCheck(d) ? "rrn_mod11_invalid" : null;
}

function ymd(y: string, m: string, d: string): { iso: string } | null {
  if (![y, m, d].every(digits) || Number(y) < 1900) return null;
  const [year, month, day] = [Number(y), Number(m), Number(d)];
  return month >= 1 && month <= 12 && day >= 1 && day <= daysIn(year, month) ? { iso: `${y}-${m.padStart(2, "0")}-${d.padStart(2, "0")}` } : null;
}

/**
 * A date cell as the importer reads it: `2024-03-04`, `2024.03.04`, `2024/3/4`, `20240304`, a trailing time, an Excel
 * serial day or full-width digits, kept as YYYY-MM-DD; a two-digit year has its own code. Date words in Korean are
 * left to the importer as typed (null): it reads them and its dry run says when it cannot, and this code holds no Korean.
 */
export function readDate(raw: string): { iso: string } | { problem: "invalid_date" | "two_digit_year" } | null {
  const invalid = { problem: "invalid_date" } as const, twoDigit = { problem: "two_digit_year" } as const;
  let text = halfWidth(raw.trim());
  if (/\p{Script=Hangul}/u.test(text)) return null;
  const cut = text.search(/[ T]/);
  if (cut >= 0 && text.slice(cut + 1).includes(":")) text = text.slice(0, cut);
  if (/^\d{6}$/.test(text)) {
    const [month, day] = [Number(text.slice(2, 4)), Number(text.slice(4, 6))];
    return month >= 1 && month <= 12 && day >= 1 && day <= 31 ? twoDigit : invalid;
  }
  // Excel's day 1 is 1900-01-01 counted from 1899-12-30; only whole days from 1900-03-01 to 2100-12-31 count.
  if (!text.startsWith("0") && /^\+?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i.test(text)) {
    const days = Number(text);
    if (Number.isInteger(days) && days >= 61 && days <= 73415) return { iso: new Date(Date.UTC(1899, 11, 30 + days)).toISOString().slice(0, 10) };
  }
  if (/^\d{8}$/.test(text)) return ymd(text.slice(0, 4), text.slice(4, 6), text.slice(6)) ?? invalid;
  const parts = text.split(/[-./]/).map((p) => p.trim()).filter(Boolean);
  if (parts.length !== 3) return invalid;
  const [y, m, d] = parts as [string, string, string];
  if (y.length === 4 && m.length <= 2 && d.length <= 2) return ymd(y, m, d) ?? invalid;
  return y.length === 2 && m.length <= 2 && d.length <= 2 && [y, m, d].every(digits) ? twoDigit : invalid;
}

const optionOf = (c: FormColumn, v: string) =>
  c.options?.find((o) => o.label === v || o.value === v) ?? c.options?.find((o) => o.label.toLowerCase() === v.toLowerCase() || o.value.toLowerCase() === v.toLowerCase());
const isMask = (v: string) => /•/.test(v) && /^[•\-\s]+$/.test(v);

/**
 * What a typed or pasted cell keeps: composed text (NFC, as the importer reads a workbook), a choice as its value, a date
 * as YYYY-MM-DD; null when it changes nothing (the mask).
 */
function readCell(c: FormColumn, text: string): string | null {
  const v = text.normalize("NFC").trim();
  if (c.kind === "identity") return isMask(v) ? null : v;
  if (!v) return "";
  if (c.kind === "choice") return optionOf(c, v)?.value ?? v;
  if (c.kind === "date") {
    const date = readDate(v);
    return date && "iso" in date ? date.iso : v;
  }
  return v;
}

/** How a kept value reads in its cell: a choice as its label, a registration number only as the mask. */
export const shownText = (c: FormColumn, v: string | undefined) =>
  !v ? "" : c.kind === "identity" ? MASK : (c.options?.find((o) => o.value === v)?.label ?? v);

export const isBlank = (form: Form, row: SheetRow) => form.columns.every((c) => !row.cells[c.key]);

function cellProblem(c: FormColumn, v: string): Problem | null {
  if (c.kind === "identity") return rrnProblem(v);
  if (c.kind === "date") {
    const date = readDate(v);
    return date && "problem" in date ? date.problem : null;
  }
  // Any other choice goes as typed: the dry run's value map reads it or asks. An identity type has no map, so it is checked here.
  if (c.key === "id_type" && !optionOf(c, v) && !ID_TYPES.has(matchKey(v))) return "id_type_invalid";
  return null;
}

/**
 * Each row's problems by column key, worked out once per row: rows are never changed in place, so an unchanged row
 * keeps its answer. A row with anything in it needs every required column; a registration number may wait only for
 * a pending hire declared NOT_ISSUED, as the importer allows. A required date (the hire date) is not refused here:
 * the importer takes the row and holds the person on Data health until it is filled in.
 */
export function problemsOf(form: Form) {
  const memo = new WeakMap<SheetRow, Readonly<Record<string, Problem>>>();
  const none: Readonly<Record<string, Problem>> = {};
  return (row: SheetRow) => {
    let out = memo.get(row);
    if (out) return out;
    const found: Record<string, Problem> = {};
    if (!isBlank(form, row)) for (const c of form.columns) {
      const v = row.cells[c.key] ?? "";
      const problem = v ? cellProblem(c, v) : !c.required || c.kind === "date" ? null : c.kind !== "identity" ? "required"
        : NOT_ISSUED.has(matchKey(row.cells.id_type ?? "")) ? null : "identity_number_required";
      if (problem) found[c.key] = problem;
    }
    out = Object.keys(found).length ? found : none;
    memo.set(row, out);
    return out;
  };
}

const blank = (seq: number): SheetRow => ({ id: `row-${seq}`, cells: {} });
const hasCells = (row: SheetRow) => Object.values(row.cells).some(Boolean);

/** The sheet ends with one empty row, so typing or pasting below the last person needs no button. */
function settled(rows: readonly SheetRow[], seq: number) {
  return rows.length && !hasCells(rows.at(-1)!) ? { rows, seq } : { rows: [...rows, blank(seq)], seq: seq + 1 };
}

/** One step: the rows become `next`, and undo brings back the rows before it. */
function commit(s: Sheet, next: readonly SheetRow[], seq = s.seq): Sheet {
  return { ...settled(next, seq), past: [...s.past.slice(1 - UNDO_STEPS), s.rows] };
}

export function sheetOf(cells: readonly Readonly<Record<string, string>>[] = []): Sheet {
  return { ...settled(cells.map((c, i) => ({ id: `row-${i}`, cells: c })), cells.length), past: [] };
}

/** Typed, pasted, filled or cleared cells as one step; the same sheet when nothing changes. */
export function change(form: Form, s: Sheet, edits: readonly Edit[], rows: readonly SheetRow[] = s.rows, seq = s.seq): Sheet {
  const columns = new Map(form.columns.map((c) => [c.key, c]));
  const index = new Map(rows.map((r) => [r.id, r]));
  const byId = new Map<string, Record<string, string>>();
  for (const e of edits) {
    const column = columns.get(e.key);
    const value = column && readCell(column, e.text);
    const row = index.get(e.id);
    if (value == null || !row) continue;
    const cells = byId.get(e.id) ?? { ...row.cells };
    if ((cells[e.key] ?? "") === value) continue;
    cells[e.key] = value;
    byId.set(e.id, cells);
  }
  if (!byId.size) return s;
  return commit(s, rows.map((r) => (byId.has(r.id) ? { id: r.id, cells: byId.get(r.id)! } : r)), seq);
}

/**
 * A pasted block written from (r, c) of the rows on screen, as one step. Rows the block runs past are added at the
 * end of the sheet unless `grow` is off (a filtered view); outsideCells counts the cells it cannot write.
 */
export function pasteRows(form: Form, s: Sheet, shown: readonly SheetRow[], block: readonly (readonly string[])[], r: number, c: number, grow = true): Sheet {
  const added = Array.from({ length: grow ? Math.max(0, r + block.length - shown.length) : 0 }, (_, i) => blank(s.seq + i));
  const edits: Edit[] = [];
  pasteBlock(block, r, c, [...shown, ...added], (_row, _r, cc) => (form.columns[cc] ? {} : undefined),
    (row, cc, text) => edits.push({ id: row.id, key: form.columns[cc]!.key, text }));
  return change(form, s, edits, added.length ? [...s.rows, ...added] : s.rows, s.seq + added.length);
}

/** Pasted cells that are not written: past the last column, or past the last row when the paste may not add rows. */
export const outsideCells = (form: Form, block: readonly (readonly string[])[], c: number, rowsLeft = Infinity) =>
  block.reduce((n, line, i) => n + line.filter((v, j) => (i >= rowsLeft || c + j >= form.columns.length) && v.trim() !== "").length, 0);

export const addRow = (s: Sheet, after: number): Sheet => commit(s, [...s.rows.slice(0, after + 1), blank(s.seq), ...s.rows.slice(after + 1)], s.seq + 1);
export const removeRows = (s: Sheet, ids: readonly string[]): Sheet => commit(s, s.rows.filter((r) => !ids.includes(r.id)));
export const undo = (s: Sheet): Sheet => (s.past.length ? { ...s, rows: s.past.at(-1)!, past: s.past.slice(0, -1) } : s);

/** "A"…"Z", "AA"…: a spreadsheet's name for the column at `i` (0-based). */
export const columnLetter = (i: number): string => (i >= 26 ? columnLetter(Math.floor(i / 26) - 1) : "") + String.fromCharCode(65 + (i % 26));

/**
 * The upload: the form's header row, then one tab-separated line per person (quoted as the paste reader reads it), and
 * each column letter bound to its field, so the server reads every column as confirmed by the person who typed it.
 */
export function uploadOf(form: Form, rows: readonly SheetRow[]) {
  const people = rows.filter((r) => !isBlank(form, r));
  const lines = [form.columns.map((c) => c.header), ...people.map((r) => form.columns.map((c) => r.cells[c.key] ?? ""))];
  return {
    text: lines.map((cells) => cells.map(tsvCell).join("\t")).join("\n"),
    columns: Object.fromEntries(form.columns.map((c, i) => [columnLetter(i), c.key])),
    rows: people.length,
    // The sheet row each file row came from: the header is the file's row 1, and blank sheet rows are not sent.
    sent: Object.fromEntries(people.map((r, i) => [i + 2, r.id])) as Readonly<Record<number, string>>,
  };
}

/** Where a dry run's row (the sent file's row number) is in the sheet; -1 when it is not one of the sheet's rows. */
export const rowOfFile = (s: Sheet, row: number) => (s.sent?.[row] ? s.rows.findIndex((r) => r.id === s.sent![row]) : -1);

// Anything that reads as a registration number stays out of the draft, whichever column it was typed into.
const numberLike = (v: string) => /\d{6}-?\d{7}/.test(numberText(v)) || parseRrn(v) !== null;
// The server stages these apart from the import's stored rows; the tab never keeps them either.
const UNKEPT = new Set(["address", "personal_email", "register_note"]);
const kept = (c: FormColumn) => c.kind !== "identity" && !UNKEPT.has(c.key);

/** The draft kept in the tab: every person's cells except registration numbers, home addresses, emails and notes. */
export function draftText(form: Form, rows: readonly SheetRow[]) {
  const keys = form.columns.filter(kept).map((c) => c.key);
  // A row that held nothing but a number keeps nothing, and is left out rather than kept as an empty line.
  return JSON.stringify(rows.map((r) => Object.fromEntries(keys.flatMap((k) => {
    const v = r.cells[k];
    return v && !numberLike(v) ? [[k, v]] : [];
  }))).filter((cells) => Object.keys(cells).length));
}

/** The sheet a draft brings back; an unreadable draft brings back an empty sheet. */
export function fromDraft(form: Form, text: string | null): Sheet {
  const keys = new Set(form.columns.filter(kept).map((c) => c.key));
  try {
    const stored: unknown = JSON.parse(text ?? "[]");
    if (!Array.isArray(stored)) return sheetOf();
    return sheetOf(stored.map((row: unknown) => Object.fromEntries(Object.entries(row && typeof row === "object" ? row : {})
      .filter((e): e is [string, string] => keys.has(e[0]) && typeof e[1] === "string" && !numberLike(e[1])))));
  } catch {
    return sheetOf();
  }
}
