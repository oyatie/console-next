// The month grid's pure parts: cell keys, range selection, drafts over a selection, paste by employee number,
// fill-as-scheduled, and the day ledger's partition. The grid component only draws what these return.
import type { components } from "@console/api/schema";
import { readDelimited } from "../../../lib/pure/sheet-text";
import { parseDraft, type DraftCode } from "./grammar";
import { readClockRows } from "./paste-clocks";
import { readBlocks, type DayRefusal } from "./paste-dates";
import { readHourRows, type PasteCheck, type PasteLeft } from "./paste-hours";
import { employeeKey, readRows } from "./paste-rows";
import { rowTitleColumn, type PasteTitle, type TitleAnswers } from "./paste-titles";

type Pos = { r: number; c: number };

export const cellKey = (employeeId: string, date: string) => `${employeeId}|${date}`;
export const splitKey = (key: string) => {
  const [employee_id, work_date] = key.split("|") as [string, string];
  return { employee_id, work_date };
};

export type Draft = { value: string; base: string | null };
export type Drafts = Readonly<Record<string, Draft>>;
type DraftState = { ok: true } | { ok: false; code: DraftCode; at?: number };
/** `hours`: hours without clock times are taken (released); otherwise they are refused as before. */
export const draftState = (d: Draft, planKind: string | undefined, hours = false): DraftState => {
  const p = parseDraft(d.value, undefined, false, { kind: planKind, hours });
  return p.ok ? { ok: true } : { ok: false, code: p.code, at: p.at };
};

/** Why a value pasted on one of a person's days could not be saved; undefined when it can. `kind`: the kind of their planned day. */
export const refusedOn = (kind: (date: string) => string | undefined, hours: boolean) => ({ date, value }: { date: string; value: string }) => {
  const state = draftState({ value, base: null }, kind(date), hours);
  return state.ok ? undefined : state.code;
};

/**
 * A draft's If-Match base: the version the person saw when they began. An existing draft keeps its base (they still see
 * their draft, not what changed under it), so a save over someone else's newer write is a 409, never a silent overwrite.
 */
export const baseOf = (drafts: Drafts, key: string, current: string | null) => (key in drafts ? drafts[key]!.base : current);

/** What a grid cell holds for the drafting tools: its plan kind and the entry the typist sees (If-Match base). `offWork`: on leave for the whole day or half of it. */
export type CellFacts = { key: string; planKind: string | undefined; entryId: string | null; own: boolean; closed: boolean; offWork?: boolean; unscheduled: boolean; notOver?: boolean };

/** A day short of a schedule, as the server's marks judge it: a day of a leave of absence with nothing recorded owes none. */
export const shortOfSchedule = (marks: readonly string[] | undefined) => marks?.includes("NO_SCHEDULE") ?? false;

type DayRead = Partial<Pick<components["schemas"]["AttendanceDay"], "off_work" | "half_leave" | "marks" | "plan">>;
/** What keeps a day from being filled as scheduled, one answer for the month grid and the day board: leave, no schedule, or a planned shift still to end. The month's read has no shift, so there today counts as over. */
export const dayFacts = (date: string, day?: DayRead) => ({
  offWork: Boolean(day?.off_work || day?.half_leave?.length),
  unscheduled: shortOfSchedule(day?.marks),
  notOver: Date.parse(`${date}T00:00:00+09:00`) + (day?.plan?.shift?.end ?? 0) * 60_000 > Date.now(),
});

type GridRow = Pick<components["schemas"]["AttendanceGridRow"], "cells">;
/** A row's cell for a date. A row carries only the days its person was on the sheet (hired, left or moved mid-month), so a day is never found by its place in the row. */
export const cellOn = (row: GridRow, date: string) => {
  const usual = row.cells[Number(date.slice(8)) - 1];
  return usual?.date === date ? usual : row.cells.find((cell) => cell.date === date);
};

/** A month-grid cell as the selection's actions read it: short of a schedule by its mark, never its plan. A day the person was not on the sheet takes nothing, like a closed one. */
export function cellFacts(key: string, row: components["schemas"]["AttendanceGridRow"], closed: boolean): CellFacts {
  const { work_date } = splitKey(key);
  const cell = cellOn(row, work_date);
  return { key, planKind: cell?.plan_kind, entryId: cell?.entry_id ?? null, own: row.own, closed: closed || !cell, ...dayFacts(work_date, cell) };
}

/** One value into every writable cell of a selection (⌘↵, fill down); own and closed cells are skipped and counted. */
export function fill(cells: readonly CellFacts[], value: string, drafts: Drafts) {
  const next: Record<string, Draft> = { ...drafts };
  let skipped = 0;
  for (const c of cells) {
    if (c.own || c.closed) skipped += 1;
    else next[c.key] = { value, base: baseOf(drafts, c.key, c.entryId) };
  }
  return { drafts: next, skipped };
}

type Skip = "locked" | "drafted" | "notOver" | "unscheduled" | "rest" | "recorded" | "leave";
/** Fill as scheduled (A3-fill): only empty work days already over. Every other day is left and counted by its reason, except one already drafted as scheduled. */
export function fillSchedule(cells: readonly CellFacts[], drafts: Drafts) {
  const next: Record<string, Draft> = { ...drafts };
  const skipped: Partial<Record<Skip, number>> = {};
  const skip = (why: Skip) => { skipped[why] = (skipped[why] ?? 0) + 1; };
  let filled = 0;
  for (const c of cells) {
    const drafted = drafts[c.key]?.value;
    if (c.own || c.closed) skip("locked");
    else if (drafted !== undefined) {
      if (drafted !== "=") skip("drafted");
    } else if (c.notOver) skip("notOver");
    else if (c.unscheduled) skip("unscheduled");
    else if (c.planKind !== "WORK" && c.planKind !== "NO_SCHEDULE") skip("rest");
    else if (c.entryId) skip("recorded");
    // An unscheduled day without the mark is a day of a leave of absence, off work by right.
    else if (c.offWork || c.planKind !== "WORK") skip("leave");
    else {
      next[c.key] = { value: "=", base: null };
      filled += 1;
    }
  }
  return { drafts: next, filled, skipped };
}

export type PasteRefusal = DayRefusal | "employeeNumberRequired" | "unlabelledMultiRow" | "unsupportedRowType" | "clockOutOnly" | "noCells";
export type PasteResult = {
  cells: { r: number; c: number; date: string; value: string }[];
  identities: { r: number; name: string; department: string }[];
  matched: number;
  missing: string[];
  ignoredColumns: string[];
  /** Rows of a sheet of hours that hold no hours of their own: its totals, and hours beside clock times. */
  ignoredRows?: string[];
  left?: PasteLeft[];
  /** Days of other months or not on screen that hold something, left out. */
  outside?: string[];
  /** The row titles asked about; nothing is read while one has no answer. */
  titles?: PasteTitle[];
  checks?: PasteCheck[];
  /** Days the sheet has for a person and holds nothing for. */
  blank?: { r: number; date: string }[];
  refusal: PasteRefusal | null;
  /** The days a refusal is about, as the heading has them. */
  refusedDays?: string;
};

type Square = { key: string; planKind: string | undefined; base: string | null; open: boolean };
/** The drafts once a paste is taken: its values on the open squares, and none where it is blank over a draft that could not be saved. */
export function takePaste(plan: PasteResult, drafts: Drafts, hours: boolean, square: (cell: { r: number; date: string }) => Square) {
  const next: Record<string, Draft> = { ...drafts };
  let locked = 0;
  for (const cell of plan.cells) {
    const { key, base, open } = square(cell);
    if (open) next[key] = { value: cell.value, base: baseOf(drafts, key, base) };
    else locked += 1;
  }
  for (const cell of plan.blank ?? []) {
    const { key, planKind, open } = square(cell), draft = drafts[key];
    if (open && draft && !draftState(draft, planKind, hours).ok) delete next[key];
  }
  return { drafts: next, locked };
}

/**
 * Parse a paste into a reviewed draft plan. Names and departments are display-only; only the declared employee number binds a row.
 * `planKind` (the kind of a person's planned day) comes with released hours: rows of hours under each person are then
 * read too, and a title nobody here knows is asked about; `answers` are what was said.
 */
export function readPaste(text: string, numbers: readonly (string | null)[], days: readonly string[], anchor: Pos, planKind?: (r: number, date: string) => string | undefined, answers: TitleAnswers = {}): PasteResult {
  const rows = readDelimited(text, { delimiter: "\t" }).filter((row) => row.some((cell) => cell.trim() !== ""));
  const byNumber = new Map(numbers.map((n, i) => [n ? employeeKey(n) : "", i] as const).filter(([n]) => n));
  const empty = (refusal: PasteRefusal, missing: string[] = [], ignoredColumns: string[] = []): PasteResult => ({
    cells: [], identities: [], matched: 0, missing, ignoredColumns, refusal,
  });
  if (!rows.length || !days.length) return empty("noCells");

  const sheet = readBlocks(rows, days);
  if (sheet) {
    if ("refusal" in sheet) return { ...empty(sheet.refusal), refusedDays: sheet.days };
    const { blocks, outside } = sheet;
    if (planKind) for (const block of blocks) if (block.role < 0) block.role = rowTitleColumn(block.rows, [block.id, block.name, block.department, ...block.dayCols]);
    const ignoredColumns = [...new Set(blocks.flatMap(({ others, role }) => others.filter((o) => o.col !== role).map((o) => o.title)))];
    const lines = readRows(blocks, byNumber);
    if (planKind && lines.some((line) => line.title)) return { ...readHourRows(lines, days, planKind, answers), ignoredColumns, outside };
    return { ...readClockRows(lines, days, (refusal, missing) => empty(refusal, missing, ignoredColumns)), ignoredColumns, outside };
  }

  const cells: PasteResult["cells"] = [], blank: { r: number; date: string }[] = [];
  const mappedTargets = new Set<string>();
  const missing = new Set<string>();
  const matched = new Set<number>();
  const add = (r: number, c: number, value: string) => {
    const date = days[c];
    if (!value) {
      if (date) blank.push({ r, date });
      return true;
    }
    if (!date) return false;
    const key = `${r}|${date}`;
    if (mappedTargets.has(key)) return false;
    mappedTargets.add(key);
    cells.push({ r, c, date, value });
    return true;
  };
  if (rows.length === 1 && !byNumber.has(employeeKey(rows[0]![0] ?? ""))) {
    for (const [i, value] of rows[0]!.entries()) if (!add(anchor.r, anchor.c + i, value.trim())) return empty("dayOutsideMonth");
    return cells.length ? { cells, identities: [], matched: 1, missing: [], ignoredColumns: [], blank, refusal: null } : empty("noCells");
  }
  for (const row of rows) {
    const number = employeeKey(row[0] ?? "");
    if (!number && row.slice(1).some((value) => value.trim())) return empty(matched.size ? "unlabelledMultiRow" : "employeeNumberRequired", [...missing]);
    const r = byNumber.get(number);
    if (r === undefined) {
      if (number) missing.add(number);
      continue;
    }
    matched.add(r);
    for (const [i, value] of row.slice(1).entries()) if (!add(r, anchor.c + i, value.trim())) return empty(days[anchor.c + i] ? "unlabelledMultiRow" : "dayOutsideMonth", [...missing]);
  }
  if (!cells.length) return empty(rows.length > 1 ? "employeeNumberRequired" : "noCells", [...missing]);
  return { cells, identities: [], matched: matched.size, missing: [...missing], ignoredColumns: [], blank, refusal: null };
}

type Ledger = components["schemas"]["AttendanceLedger"];
const PARTS = ["no_schedule", "rest", "no_record", "missing_out", "absent", "outside", "trip", "late_or_early", "normal", "pending"] as const;
/** The ledger's parts in reading order, and whether they add up to the people in scope (G8: a gap is a bug). */
export const ledgerParts = (l: Ledger) => ({ parts: PARTS.map((k) => [k, l[k]] as const), adds: PARTS.reduce((n, k) => n + l[k], 0) === l.people });
