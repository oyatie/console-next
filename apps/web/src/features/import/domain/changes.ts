// The cells an import changes for people on file (spec E7-update), flattened from the dry run's planned rows. Pure.
import type { ImportDeferred, ImportRow } from "./contract";

/**
 * One changed cell: whose (the row's source key, the person on file, employee number and name), which field, now → file, and the
 * procedure that owns it when the import only names the difference (`route`), else none (recorded as a correction).
 */
export type ChangedCell = { key: string; person?: string | null; number?: string; name: string; field: string; from?: string | null; to?: string | null; route?: ImportDeferred["route"] };

/** The differences of a row that another procedure makes. An exit cell that is no exit is nobody's task: those have a list of their own. */
export const heldTasks = (r: ImportRow) => (r.deferred ?? []).filter((d) => d.route !== "not_exit");

/** Every cell an update row changes, then every difference another procedure owns, in row order. */
export const changedCells = (rows: readonly ImportRow[]): ChangedCell[] =>
  rows.flatMap((r) => [
    ...(r.outcome === "update" ? (r.diff ?? []) : []).map((d) => ({ key: r.source_key, person: r.employee_id, number: r.employee_number, name: r.name, field: d.field, from: d.from, to: d.to })),
    ...heldTasks(r).map((d) => ({ key: r.source_key, person: r.employee_id, number: r.employee_number, name: r.name, field: d.field, from: d.from, to: d.to, route: d.route })),
  ]);

/** The differences of applied rows that the import did not write, so the done step names each and the flow that makes it. */
export const heldChanges = (rows: readonly ImportRow[]): { key: string; person?: string | null; name: string; change: ImportDeferred }[] =>
  rows
    .filter((r) => r.outcome === "insert" || r.outcome === "update" || r.outcome === "unchanged")
    .flatMap((r) => (r.deferred ?? []).map((change, at) => ({ key: `${r.source_key}:${at}`, person: r.employee_id, name: r.name, change })));

/**
 * New people still employed who come in with no department: what go-live asks about. Counted apart from the unplaced
 * chip, which stops counting someone once their legal entity places them at a workplace.
 */
export const withoutDepartment = (rows: readonly ImportRow[]): number =>
  rows.filter((r) => r.outcome === "insert" && r.new_person != null && r.new_person.status !== "EXITED" && !r.new_person.org_unit_id).length;
