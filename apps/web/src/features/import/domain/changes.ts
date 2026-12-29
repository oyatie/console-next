// The cells an import changes for people on file (spec E7-update), flattened from the dry run's planned rows. Pure.
import { tsvCell } from "../../../lib/pure/sheet-text";
import { fieldLabel } from "../present";
import type { HeldChange, ImportDeferred, ImportOutcome, ImportRow } from "./contract";

/**
 * One changed cell: whose (the row's source key, the person on file, employee number and name), which field, now → file, and the
 * procedure that owns it when the import only names the difference (`route`), else none (recorded as a correction).
 * `staged`: the value is taken from the file and is not sent to this page.
 */
export type ChangedCell = { key: string; person?: string | null; number?: string; name: string; field: string; from?: string | null; to?: string | null; route?: ImportDeferred["route"]; staged?: true };

/** The fields a row takes from the file whose values the plan does not carry (a home address, a personal email). */
export const stagedOnly = (r: ImportRow): string[] => (r.staged_facts ?? []).filter((field) => !(r.facts ?? []).some((c) => c.field === field));

/** The differences of a row that another procedure makes. An exit cell that is no exit is nobody's task: those have a list of their own. */
export const heldTasks = (r: Pick<ImportRow, "deferred">) => (r.deferred ?? []).filter((d) => d.route !== "not_exit");

export type RowOutcome = ImportOutcome | "held";
/** What the page says became of a row: "no change" only when the file says nothing else than the record does. */
export const rowOutcome = (r: Pick<ImportRow, "outcome" | "deferred">): RowOutcome => (r.outcome === "unchanged" && heldTasks(r).length > 0 ? "held" : r.outcome);

/** Every cell an update row changes, then every difference another procedure owns, in row order. */
export const changedCells = (rows: readonly ImportRow[]): ChangedCell[] =>
  rows.flatMap((r) => {
    const who = { key: r.source_key, person: r.employee_id, number: r.employee_number, name: r.name };
    const written = r.outcome === "update" ? [...(r.diff ?? []), ...(r.facts ?? [])] : [];
    const staged = r.outcome === "update" ? stagedOnly(r) : [];
    return [
      ...written.map((d) => ({ ...who, field: d.field, from: d.from, to: d.to })),
      ...staged.map((field) => ({ ...who, field, staged: true as const })),
      ...heldTasks(r).map((d) => ({ ...who, field: d.field, from: d.from, to: d.to, route: d.route })),
    ];
  });

type HeldRow = Pick<ImportRow, "source_key" | "name" | "employee_id" | "employee_number" | "outcome" | "deferred">;

/** The differences of applied rows that the import did not write, so the done step names each and the flow that makes it. */
export const heldChanges = (rows: readonly HeldRow[]): HeldChange[] =>
  rows
    .filter((r) => r.outcome === "insert" || r.outcome === "update" || r.outcome === "unchanged")
    .flatMap(({ source_key, name, employee_id, employee_number, deferred }) => (deferred ?? []).map((change) => ({ source_key, name, employee_id, employee_number, ...change })));

const ORDERED = { TRANSFER: "org_unit", PROMOTE: "position" } as const;

/**
 * The lines a bulk appointment of `kind` reads (employee number, new unit or position, name) under a line that names
 * the columns. A person with no employee number has no line, and a move to another legal entity is no appointment.
 */
export function appointmentLines(changes: readonly HeldChange[], kind: keyof typeof ORDERED): { paste: string; count: number } {
  const field = ORDERED[kind];
  const people = changes.filter((h) => h.field === field && h.route === "lifecycle_transfer" && h.employee_number && h.to);
  // The sheet names a unit by its path as the org chart shows it; a file may write the same path with > between.
  const target = (h: HeldChange) => kind === "TRANSFER" ? h.to!.split(/\s*[>›＞]\s*/).join(" › ") : h.to!;
  const lines = [[fieldLabel("employee_number"), fieldLabel(field), fieldLabel("name")], ...people.map((h) => [h.employee_number!, target(h), h.name])];
  return { paste: lines.map((cells) => cells.map(tsvCell).join("\t")).join("\n"), count: people.length };
}

/**
 * New people still employed who come in with no department: what go-live asks about. Counted apart from the unplaced
 * chip, which stops counting someone once their legal entity places them at a workplace.
 */
export const withoutDepartment = (rows: readonly ImportRow[]): number =>
  rows.filter((r) => r.outcome === "insert" && r.new_person != null && r.new_person.status !== "EXITED" && !r.new_person.org_unit_id).length;
