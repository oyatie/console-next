// The bulk correction grid (spec E6-grid, MR-27): which fields it edits and how, how a typed or pasted cell reads,
// and what each row amounts to. Pure.
import type { components } from "@console/api/schema";
import { readDelimited } from "../../../lib/pure/sheet-text";
import { manualAddress } from "../../../lib/pure/address";
import { isMasked } from "./card";

type Preview = components["schemas"]["BulkEmployeeCorrectionPreview"];
type Result = components["schemas"]["BulkEmployeeCorrectionResult"];
type Counts = Preview["counts"];

const sumCounts = (cs: readonly Counts[]): Counts => ({
  selected: cs.reduce((n, c) => n + c.selected, 0),
  change: cs.reduce((n, c) => n + c.change, 0),
  pending: cs.reduce((n, c) => n + c.pending, 0),
  unchanged: cs.reduce((n, c) => n + c.unchanged, 0),
  refused: cs.reduce((n, c) => n + c.refused, 0),
});

/**
 * The checks of a correction sent in several requests, read as one: rows in order, counts and each shared field's
 * count summed, a step-up if any asks it. The digests stay per request: each write is bound to its own.
 */
export function mergePreviews(parts: readonly Preview[]): Preview {
  if (parts.length === 1) return parts[0]!;
  const shared: NonNullable<Preview["shared_fields"]> = {};
  for (const p of parts) for (const [k, v] of Object.entries(p.shared_fields ?? {})) shared[k] = { after: shared[k]?.after ?? v.after, count: (shared[k]?.count ?? 0) + v.count };
  return { ...parts[0]!, counts: sumCounts(parts.map((p) => p.counts)), step_up_required: parts.some((p) => p.step_up_required), shared_fields: parts.some((p) => p.shared_fields) ? shared : undefined, rows: parts.flatMap((p) => p.rows) };
}

/** The results of a correction written in several requests, read as one. */
export function mergeResults(parts: readonly Result[]): Result {
  if (parts.length === 1) return parts[0]!;
  return { ...parts[0]!, counts: sumCounts(parts.map((p) => p.counts)), review_required: parts.some((p) => p.review_required), rows: parts.flatMap((p) => p.rows) };
}

/** How a column is recorded: at once (a correction), after a second person, or as a first record. */
export type GridClass = "now" | "second" | "first";
export type GridKind = "text" | "date" | "sex" | "type" | "address";
export type GridField = { key: GridKey; kind: GridKind; cls: GridClass };

export const GRID_FIELDS = [
  { key: "sex", kind: "sex", cls: "now" },
  { key: "address", kind: "address", cls: "now" },
  { key: "job", kind: "text", cls: "now" },
  { key: "name", kind: "text", cls: "now" },
  { key: "work_email", kind: "text", cls: "now" },
  { key: "register_note", kind: "text", cls: "now" },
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
 */
export const refusedCells = (p: Preview): Record<string, Record<string, string>> =>
  Object.fromEntries(p.rows.filter((r) => r.outcome === "REFUSED").map((r) => [r.employee_id, Object.fromEntries((r.refusals ?? []).flatMap((x) => (x.field ? [[x.field, x.code]] : [])))]));

/**
 * Reads a typed or pasted cell. Blank keeps the current value (spec E6: a blank paste keeps); the empty-set sign clears a
 * text field. A choice is matched on its words (`words` maps each server value to how it reads).
 */
export function readCell(f: GridField, raw: string, words: Readonly<Record<string, string>>): Cell {
  const v = raw.trim();
  if (!v) return { keep: true };
  if (v === "∅") return f.kind === "text" || f.kind === "address" ? { send: null } : { bad: "choice" };
  if (f.kind === "date") {
    const m = /^(\d{4})[-./]?(\d{1,2})[-./]?(\d{1,2})\.?$/.exec(v.replace(/\s/g, ""));
    const iso = m ? `${m[1]}-${m[2]!.padStart(2, "0")}-${m[3]!.padStart(2, "0")}` : "";
    return m && !Number.isNaN(Date.parse(`${iso}T00:00:00Z`)) && new Date(`${iso}T00:00:00Z`).toISOString().startsWith(iso) ? { send: iso } : { bad: "date" };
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
  v == null || v === "" ? "" : f.kind === "address" && typeof v === "object" ? String((v as { road_addr_part1?: string }).road_addr_part1 ?? "") : f.kind === "sex" || f.kind === "type" ? (words[String(v)] ?? String(v)) : String(v);

/** A recorded value the server shows only as its mask cannot be compared with a pasted one, so a pasted block keeps it. */
export const keepsOnPaste = isMasked;

/** How a value the server's check returns (text; an address as its JSON) reads in the grid. */
export function shownText(f: GridField, raw: string | null | undefined, words: Readonly<Record<string, string>>) {
  if (f.kind !== "address" || !raw) return shownValue(f, raw, words);
  try {
    return shownValue(f, JSON.parse(raw), words);
  } catch {
    return raw;
  }
}

/** Tab-separated rows as a spreadsheet copy gives them (a trailing newline is not a row). */
export const parseTsv = (text: string) => readDelimited(text, { delimiter: "\t" });

export type RowState = { changed: number; errors: number };
/** A row's status from its cells: how many differ from the record, how many are not values. */
export function rowState(cells: readonly Cell[], current: readonly string[], typed: readonly string[]): RowState {
  let changed = 0, errors = 0;
  cells.forEach((c, i) => {
    if ("bad" in c) errors++;
    else if ("send" in c && typed[i]!.trim() !== current[i]) changed++;
  });
  return { changed, errors };
}

/** Counts per column and per path from the server's preview (only fields whose value differs are listed). */
export const previewCounts = (p: Preview) => {
  const cells = p.rows.flatMap((r) => (r.outcome === "REFUSED" ? [] : r.fields));
  return { people: p.rows.filter((r) => r.outcome === "CHANGE" || r.outcome === "PENDING").length, cells: cells.length, now: cells.filter((f) => f.path !== "SECOND_PERSON").length, second: cells.filter((f) => f.path === "SECOND_PERSON").length, refused: p.rows.filter((r) => r.outcome === "REFUSED").length };
};
