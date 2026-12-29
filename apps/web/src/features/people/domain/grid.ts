// The bulk correction grid (spec E6-grid, MR-27): which fields it edits and how, how a typed or pasted cell reads,
// and what each row amounts to. Pure.
import type { components } from "@console/api/schema";
import { readDelimited } from "../../../lib/pure/sheet-text";
import { manualAddress } from "../../../lib/pure/address";
import { isMasked } from "./card";
import { normalizeDate } from "./fix";
import { qualificationNames } from "./roster-facts";

type Preview = components["schemas"]["BulkEmployeeCorrectionPreview"];
type Result = components["schemas"]["BulkEmployeeCorrectionResult"];

/** How a column is recorded: at once (a correction), after a second person, or as a first record. */
export type GridClass = "now" | "second" | "first";
export type GridKind = "text" | "date" | "sex" | "type" | "address" | "code" | "list";
export type GridField = { key: GridKey; kind: GridKind; cls: GridClass };

export const GRID_FIELDS = [
  { key: "sex", kind: "sex", cls: "now" },
  { key: "address", kind: "address", cls: "now" },
  { key: "job", kind: "text", cls: "now" },
  { key: "name", kind: "text", cls: "now" },
  { key: "work_email", kind: "text", cls: "now" },
  { key: "personal_email", kind: "text", cls: "now" },
  { key: "register_note", kind: "text", cls: "now" },
  { key: "nationality", kind: "code", cls: "now" },
  { key: "residence_status", kind: "code", cls: "now" },
  { key: "residence_end_date", kind: "date", cls: "now" },
  { key: "first_hire_date", kind: "date", cls: "now" },
  { key: "leave_base_date", kind: "date", cls: "now" },
  { key: "leave_settlement_basis", kind: "type", cls: "now" },
  { key: "work_arrangement", kind: "type", cls: "now" },
  { key: "qualifications", kind: "list", cls: "now" },
  { key: "severance_interim_date", kind: "date", cls: "now" },
  { key: "hire_date", kind: "date", cls: "second" },
  { key: "birth_date", kind: "date", cls: "second" },
  { key: "employee_number", kind: "text", cls: "second" },
  { key: "employment_type", kind: "type", cls: "second" },
] as const satisfies readonly { key: string; kind: GridKind; cls: GridClass }[];
export type GridKey = (typeof GRID_FIELDS)[number]["key"];
/** Fields the catalog lists but the grid never edits, with where they are changed instead (spec E6-columns). */
export const ROUTED = { org_unit: "act", worksite_name: "act", company: "act", rrn: "card", careers: "import", restricted: "none" } as const;
/** The columns a new grid starts with (spec E6-grid draws sex, address and job). */
export const DEFAULT_COLUMNS: readonly GridKey[] = ["sex", "address", "job"];

export const TYPES = ["REGULAR", "CONTRACT", "PART_TIME", "DAILY", "INTERN", "EXECUTIVE", "DISPATCHED_IN", "OUTSOURCED_ON_SITE", "FREELANCE"] as const;

/** A typed cell, read: the value to send, nothing to send (blank keeps the value), or why it is not one. */
export type Cell = { send: unknown } | { keep: true } | { bad: "date" | "choice" | "address"; suggest?: string } | { bad: "server"; code: string; suggest?: undefined };

/**
 * The cells the server refused at the check (BE-EMP-UI §6): per person, each refused field's code. They stay errors in
 * the grid until typed again. A refusal of the whole row (stale record, unknown person) names no cell: the check lists it.
 * A row that is saved may still have a cell refused (one nobody here may correct).
 */
export const refusedCells = (p: Preview): Record<string, Record<string, string>> =>
  Object.fromEntries(p.rows.filter((r) => r.outcome === "REFUSED" || r.refusals?.length).map((r) => [r.employee_id, Object.fromEntries((r.refusals ?? []).flatMap((x) => (x.field ? [[x.field, x.code]] : [])))]));

/** Whether a commit left a person's cell out: every cell of a refused row, and one it held for a passkey. */
export const unsavedCells = (result: Result) => {
  const rows = new Map(result.rows.map((r) => [r.employee_id, r]));
  return (person: string, field: string) => {
    const row = rows.get(person);
    return row?.outcome === "REFUSED" || row?.held?.includes(field) === true;
  };
};

/** What the server keeps for everyone: these are changed, never cleared. */
const NEEDED: readonly GridKey[] = ["name", "hire_date", "birth_date", "employee_number", "employment_type"];
export const clears = (key: GridKey) => !NEEDED.includes(key);
/** Left empty, or the empty-set sign. */
export const isBlank = (text: string) => ["", "∅"].includes(text.trim());

/**
 * Reads a typed cell or a pasted value (a pasted blank never gets here: it keeps what is recorded). Left blank, it clears
 * what may be cleared. A choice is matched on its words (`words` maps each server value to how it reads).
 */
export function readCell(f: GridField, raw: string, words: Readonly<Record<string, string>>): Cell {
  const v = raw.trim();
  if (isBlank(v)) return clears(f.key) ? { send: null } : { keep: true };
  // A code (a country, a visa status) is checked by the server against its catalog.
  if (f.kind === "code") return { send: v.toUpperCase() };
  if (f.kind === "list") return { send: qualificationNames(v) };
  if (f.kind === "date") {
    const date = normalizeDate(v);
    return date ? { send: date } : { bad: "date" };
  }
  if (f.kind === "sex" || f.kind === "type") {
    const hit = Object.entries(words).find(([code, w]) => w === v || code === v.toUpperCase());
    if (hit) return { send: hit[0] };
    const near = Object.entries(words).find(([, w]) => w.replace(/\s/g, "").includes(v.replace(/\s/g, "")) || v.replace(/\s/g, "").includes(w.replace(/\s/g, "")));
    return { bad: "choice", suggest: near?.[1] };
  }
  if (f.kind === "address") {
    // A recorded address shows as the server's mask, and a mask edited around is not an address.
    const a = !isMasked(v) && manualAddress(v);
    return a ? { send: a } : { bad: "address" };
  }
  return { send: v };
}

/** How a cell's current value reads in the grid (a recorded address is the server's mask; a checked one, its JSON). */
export const shownValue = (f: GridField, v: unknown, words: Readonly<Record<string, string>>) =>
  v == null || v === "" ? "" : Array.isArray(v) ? v.join(", ") : f.kind === "address" && typeof v === "object" ? String((v as { road_addr_part1?: string }).road_addr_part1 ?? "") : f.kind === "sex" || f.kind === "type" ? (words[String(v)] ?? String(v)) : String(v);

/** A recorded value the server shows only as its mask cannot be compared with a pasted one, so a pasted block keeps it. */
export const keepsOnPaste = isMasked;

/** How a value the server's check returns (text; an address as its JSON) reads in the grid. */
export function shownText(f: GridField, raw: string | null | undefined, words: Readonly<Record<string, string>>) {
  if ((f.kind !== "address" && f.kind !== "list") || !raw) return shownValue(f, raw, words);
  try {
    return shownValue(f, JSON.parse(raw), words);
  } catch {
    return raw;
  }
}

/** Tab-separated rows as a spreadsheet copy gives them (a trailing newline is not a row). */
export const parseTsv = (text: string) => readDelimited(text, { delimiter: "\t" });

export type RowState = { changed: number; errors: number; /** Of the changed cells, those left empty. */ emptied: number };
/** A row's status from its cells: how many differ from the record, how many are not values. */
export function rowState(cells: readonly Cell[], current: readonly string[], typed: readonly string[]): RowState {
  let changed = 0, errors = 0, emptied = 0;
  cells.forEach((c, i) => {
    if ("bad" in c) errors++;
    else if ("send" in c && typed[i]!.trim() !== current[i]) {
      changed++;
      if (c.send === null) emptied++;
    }
  });
  return { changed, errors, emptied };
}

/** The editor's own row: held for somebody else, never an error of theirs to fix. */
export const ownHeld = (r: { code?: string | null }) => r.code === "own_record_forbidden";
/** Counts per column and per path from the server's preview (only fields whose value differs are listed). */
export const previewCounts = (p: Preview) => {
  const cells = p.rows.flatMap((r) => (r.outcome === "REFUSED" ? [] : r.fields));
  return { people: p.rows.filter((r) => r.outcome === "CHANGE" || r.outcome === "PENDING").length, cells: cells.length, now: cells.filter((f) => f.path !== "SECOND_PERSON").length, second: cells.filter((f) => f.path === "SECOND_PERSON").length, emptied: cells.filter((f) => f.after === null).length, refused: p.rows.filter((r) => r.outcome === "REFUSED" && !ownHeld(r)).length };
};
