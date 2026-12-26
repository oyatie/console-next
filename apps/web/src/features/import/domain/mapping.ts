// How the operator tells the server where a sheet's header is and what each column is (IMPORT-2 `mapping`), sent with
// the file again. Only sheets the operator edited are sent; the server detects the rest on its own.
import { repeats } from "../../../reference/import/aliases.json";
import type { ImportSheet } from "./contract";
import { exitsAnswered, keepingExits, type ExitDay } from "./exit-columns";
import { isAllowedTargetForHeader } from "./restricted";

export type SheetMapping = { header_row?: number; columns?: Record<string, string | null>; skip?: boolean; two_digit_year_base?: string; exit_day?: Record<string, ExitDay> };
export type Mapping = Record<string, SheetMapping>;
/** A column of the header row the operator maps: its letter, the label in the cell, and the target chosen (null: not imported). */
/**
 * `filled`: how many cells under the header hold a value, when the server counted them. `source`: why the column has its
 * target (the server's word, or `operator` once picked here). `samples`: its first values as the preview served them
 * (masked there), for display only: `sheetMapping` never sends them.
 */
export type DraftColumn = { column: string; label: string; target: string | null; hidden?: boolean; filled?: number; source?: string; samples?: (string | null)[] };
/** `two_digit_year_base`: the base date the operator approved for reading the sheet's two-digit-year dates, or null. */
export type Draft = { header_row: number | null; columns: DraftColumn[]; skip: boolean; two_digit_year_base?: string | null };

/** What a person answered for a sheet and no reading holds yet: only that, never what the reading said beside it. */
export type Answers = Omit<SheetMapping, "exit_day">;
/** The answers by the sheet's name. */
export type Unsent = ReadonlyMap<string, Answers>;
/** One more answer. Another header row starts the columns over. */
export const answer = (before: Answers | undefined, next: Answers): Answers =>
  ({ ...before, ...next, columns: { ...(next.header_row == null ? before?.columns : {}), ...next.columns } });

/** The answers left once a reading made with `mapping` is on the page: all that it was not made with. */
export const unsentAfter = (unsent: Unsent, mapping: Mapping): Unsent =>
  new Map([...unsent].flatMap(([name, { skip, ...rest }]) => {
    const read = mapping[name];
    if (!read) return [[name, { skip, ...rest }]];
    const left: Answers = skip === (read.skip ?? false) ? {} : { skip };
    // Under another header row, or in a sheet that was skipped, none of its columns was read.
    const columns = Object.entries(rest.columns ?? {}).filter(([c, target]) => read.columns?.[c] !== target);
    if (read.skip || (rest.header_row ?? read.header_row) !== read.header_row) Object.assign(left, rest);
    else if (columns.length > 0) left.columns = Object.fromEntries(columns);
    if (rest.two_digit_year_base !== read.two_digit_year_base) left.two_digit_year_base = rest.two_digit_year_base;
    return Object.values(left).some((x) => x !== undefined) ? [[name, left]] : [];
  }));

/** The `mapping` form part, or nothing when every sheet is as the server read it. */
export const mappingJson = (m: Mapping) => (Object.keys(m).length ? JSON.stringify({ sheets: m }) : undefined);

/** A header row's label cells: the served columns at the detected row, else the candidate row's cells (nothing mapped yet). */
export function columnsAt(s: ImportSheet, row: number | null): DraftColumn[] {
  if (row == null) return [];
  if (row === s.header_row && s.columns?.length) {
    return s.columns.map((c) => {
      const target = c.target && isAllowedTargetForHeader(c.label, c.target) ? c.target : null;
      // A target set aside here no longer has the served reason.
      return { column: c.column, label: c.label, target, hidden: c.hidden, filled: c.filled, source: target === c.target ? c.source : undefined, samples: c.samples };
    });
  }
  const cand = s.header_candidates?.find((c) => c.row === row);
  return (cand?.cells ?? []).map((c) => ({ column: c.column, label: c.label, target: null }));
}

/**
 * A sheet as it stands on the page: as the server read it (or at its likeliest header row when it read none), under what
 * a person answered since. It keeps the base date for two-digit years the operator already approved for it.
 */
export function draftOf(s: ImportSheet, held?: SheetMapping, own: Answers = {}): Draft {
  const served = s.header_row ?? s.header_candidates?.[0]?.row ?? null;
  // A row that this reading does not offer is asked for again.
  const row = own.header_row == null ? served : own.header_row === s.header_row || s.header_candidates?.some((c) => c.row === own.header_row) ? own.header_row : null;
  const columns = columnsAt(s, row).map((c) => {
    const target = own.columns?.[c.column];
    return target === undefined ? c : { ...c, target, source: "operator" };
  });
  return { header_row: row, columns, skip: own.skip ?? s.status === "skipped", two_digit_year_base: own.two_digit_year_base ?? held?.two_digit_year_base ?? null };
}

export type DraftProblem = "header" | "name" | "duplicate" | "restricted" | "yearBase";
/** Why a draft cannot be sent yet (the server refuses the same: mapping_header_row_required, _name_required, _duplicate_target, mapping_restricted_column). */
export function draftProblem(d: Draft): DraftProblem | null {
  if (d.skip) return null;
  if (d.header_row == null) return "header";
  if (problemColumns(d, "restricted").length > 0) return "restricted";
  const targets = d.columns.map((c) => c.target).filter((x): x is string => x != null);
  if (!targets.includes("name")) return "name";
  if (problemColumns(d, "duplicate").length > 0) return "duplicate";
  // A ticked approval whose day the date field cleared or refused (it hands over "") would be dropped from the mapping.
  if (d.two_digit_year_base === "" && targets.some((x) => DATED.has(x))) return "yearBase";
  return null;
}

/** The columns a problem is about: those that may not bring their field, or all that bring the first field chosen for more than one. */
export function problemColumns(d: Draft, problem: DraftProblem): DraftColumn[] {
  if (problem === "restricted") return d.columns.filter((c) => !isAllowedTargetForHeader(c.label, c.target));
  if (problem !== "duplicate") return [];
  const alike = (target: string | null) => d.columns.filter((c) => c.target === target);
  return alike(d.columns.find((c) => c.target && !REPEATS.has(c.target) && alike(c.target).length > 1)?.target ?? "");
}

/**
 * The sheet's part of `mapping`: skipped, its header row and every column's target, or (a sheet skipped before, with no
 * header read yet: r3:hire-18) read again this time, the server finding its header.
 */
export const sheetMapping = (d: Draft): SheetMapping =>
  d.skip ? { skip: true }
  : d.header_row == null ? { skip: false }
  : {
    header_row: d.header_row,
    columns: Object.fromEntries(d.columns.map((c) => [c.column, c.target])),
    ...(d.two_digit_year_base && d.columns.some((c) => DATED.has(c.target ?? "")) ? { two_digit_year_base: d.two_digit_year_base } : {}),
  };

/** Fields that several columns may bring together, by the server's own list: a roster names qualifications one per column, and its exit dates under more than one heading. */
export const REPEATS: ReadonlySet<string> = new Set(repeats);

/** The targets whose two-digit years a base date the operator approves lets the server read. */
export const DATED = new Set(["hire_date", "exit_date"]);

/** A sheet skipped (by the operator or remembered from an earlier import) whose header was never read: un-skipping reads it. */
export const rereadsSkipped = (s: ImportSheet, d: Draft) => !d.skip && s.status === "skipped" && d.header_row == null;

/** Column sources a person already chose: the tenant's saved mapping, the columns of our own form, or this file's own mapping. */
const SAVED_SOURCES = new Set(["remembered", "form", "operator"]);

/**
 * Sheets waiting for a confirmation whose every column is as the tenant's saved mapping (or our form) reads it and whose
 * every exit column is answered, so one action of a person can confirm them together. A column suggested from a header
 * or from its values is not covered.
 */
export const savedMappingSheets = (sheets: readonly ImportSheet[], mapping: Mapping = {}) =>
  sheets.filter((s) => s.needs_confirmation && exitsAnswered(s, mapping) && s.header_row != null && (s.columns?.length ?? 0) > 0
    // A column that holds values under no header is never remembered: it is listed, mapped to nothing.
    && s.columns!.every((c) => SAVED_SOURCES.has(c.source) || (c.label === "" && c.target == null)) && draftProblem(draftOf(s)) === null);

/** The mapping that confirms those sheets exactly as they stand on the page. */
export const confirmingSaved = (mapping: Mapping, sheets: readonly ImportSheet[], unsent: Unsent = new Map()): Mapping =>
  ({ ...mapping, ...Object.fromEntries(sheets.map((s) => [s.name, keepingExits(sheetMapping(draftOf(s, mapping[s.name], unsent.get(s.name))), s, mapping)])) });

/** Sheets that keep the dry run closed until the operator confirms their bindings. */
export const sheetsToMap = (sheets: readonly ImportSheet[]) => sheets.filter((s) => s.status === "needs_mapping");
