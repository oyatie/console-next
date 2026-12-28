import { ID_TYPE, IMPORT_OUTCOME, LEAVE_TYPE, label } from "../../lib/labels";
// Words for the import contract's codes. Every enum on screen goes through here, never the raw code.
import { i18n, isMessageId, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { Classification, ImportDeferred, ImportOutcome, ImportReport, ImportRow, ReasonCatalogEntry, ReviewItem } from "./domain/contract";

/** A code's words when the catalog has them; otherwise the code (a value the server added after this build). */
const known = (id: string, code: string) => (isMessageId(id) ? t(id) : code);

/** A target, diff or deferred field, worded as the employee field it fills. */
export const fieldLabel = (field: string) => field === "home_branch_id" ? t("importRollback.homeBranch") : known(`import.target.${field}`, field);

export const classLabel = (c: Classification) => t(`import.class.${c}`);

export const outcomeLabel = (o: ImportOutcome) => label(IMPORT_OUTCOME, o);
/** Where a column's meaning came from: the built-in labels, the tenant's memory, or the operator just now. */
export const sourceLabel = (s: string) => known(`importSheet.source.${s}`, s);
export const candidateBasisLabel = (basis: string) => known(`importValues.basis.${basis}`, basis);

const OWN = { own_record: "importChanges.ownRecord", makers_record: "importChanges.makersRecord" } as const;
/** A line held because it is on the record of somebody who made this import: the reader, or another person. */
export const heldAsOwn = (route: string): route is keyof typeof OWN => route in OWN;
export const routeLabel = (r: ImportDeferred["route"]) => (heldAsOwn(r) ? t(OWN[r]) : known(`import.route.${r}`, r));
export const refusalLabel = (code: string) =>
  known(`import.refusal.${code}`, known(`importReview.refusal.${code}`, code));
export const employmentTypeLabel = (code: string) => known(`enum.employmentType.${code}`, code);
export const employeeStatusLabel = (code: string) => known(`enum.employeeStatus.${code}`, code);
export const idTypeLabel = (code: string) => label(ID_TYPE, code);
export const leaveTypeLabel = (code: string) => known(`import.leaveType.${code}`, label(LEAVE_TYPE, code));
export const matchedLabel = (m: NonNullable<ImportRow["matched_by"]>) => known(`import.matched.${m}`, m);
export const numberSourceLabel = (s: string) => known(`import.numberSource.${s}`, s);

/** The opening-date review of a new person without a hire date: placed from the apply day, so no hire date is named. */
export const undatedOpening = (i: ReviewItem, row?: ImportRow) =>
  i.reason === "workplace_not_open_on_date" && row?.new_person != null && !row.new_person.hire_date;

/** The text an item is about. An opening-date item carries the opening date (its placement day): it is about the file's hire date. */
export const itemValue = (i: ReviewItem, row?: ImportRow) =>
  i.reason === "workplace_not_open_on_date" ? (row?.new_person?.hire_date ?? null) : i.value;

/** A needs-review reason: a queue reason, else a refusal code worded as one. */
export const reviewReasonLabel = (i: ReviewItem, row?: ImportRow) => {
  if (undatedOpening(i, row)) return t("importReview.reason.workplace_not_open_on_date_undated");
  const id = `importReview.reason.${i.reason}`;
  return isMessageId(id) ? t(id) : refusalLabel(i.reason);
};
/** A remembered or served choice of a value map (employment status, leave type) in words. */
export const choiceLabel = (decision: string, choice: string) =>
  decision === "status_map" ? employeeStatusLabel(choice) : decision === "leave_type_map" ? leaveTypeLabel(choice) : decision === "employment_type_map" ? employmentTypeLabel(choice) : choice;
export const decisionLabel = (d: string) => known(`import.decision.${d}`, d);

/** The words of an import error code this screen knows better than the generic copy (CommandError `own`). */
export const importError = (code: string) => {
  if (code === "import_apply_timed_out") return t("import.timedOut");
  for (const id of [`import.error.${code}`, `importReview.error.${code}`, `import.refusal.${code}`, `importReview.refusal.${code}`]) {
    if (isMessageId(id)) return t(id);
  }
  return undefined;
};

/** A value before or after a change; a blank one is said, never left as an empty gap. */
export const shown = (v?: string | null) => (v == null || v === "" ? t("import.rows.blank") : v);

/** A roster fact's value in words: a date as a date, a code by its name, a list of names joined. */
export function factText(field: string, v: unknown): string {
  // The plan carries qualifications in their stored form, a JSON list of names.
  if (field === "qualifications" && typeof v === "string" && v.startsWith("[")) {
    try { return factText(field, JSON.parse(v)); } catch { return v; }
  }
  if (Array.isArray(v)) return v.length ? v.join(", ") : shown(null);
  const raw = v == null ? null : String(v);
  if (!raw) return shown(raw);
  if (field === "first_hire_date" || field === "leave_base_date" || field === "severance_interim_date") return fmtDate(raw);
  if (field === "leave_settlement_basis") return known(`rosterFacts.leaveBasis.${raw}`, raw);
  if (field === "work_arrangement") return known(`attendancePatterns.kind.${raw}`, raw);
  return raw;
}

/** One side of a planned change. A change with neither side is a value the server never sends (a registration number, an address). */
export const changeText = (c: { field: string; from?: string | null; to?: string | null }, side: "from" | "to") =>
  c.from == null && c.to == null ? "—" : c.field === "employment_type" && c[side] ? employmentTypeLabel(c[side]) : factText(c.field, c[side]);
/** A planned change in one line; one without its values is named only. */
export const changeLine = (c: Parameters<typeof changeText>[0]) =>
  c.from == null && c.to == null ? fieldLabel(c.field) : t("import.rows.change", { field: fieldLabel(c.field), before: changeText(c, "from"), after: changeText(c, "to") });

/** The columns of the file of rows left out. */
export const LEFT_OUT = ["sheet", "row", "source_key", "employee_number", "outcome", "reason_code", "changes"];

/** What the file of rows left out holds: the rows not applied, then the own lines somebody else is to write, with their changes. */
export const leftOut = (skipped: NonNullable<ImportReport["skipped_rows"]>, held: NonNullable<ImportReport["held_rows"]>) => [
  ...skipped.map((x) => [x.sheet, x.row, x.source_key, x.employee_number ?? "", x.outcome, x.reason_code ?? "", ""]),
  ...held.filter((x) => x.deferred.some((d) => heldAsOwn(d.route)))
    .map((x) => [x.sheet, x.row, x.source_key, x.employee_number ?? "", x.outcome, x.deferred[0]!.route, x.deferred.map(changeLine).join("; ")]),
];

/** A reason code's words: a tenant code carries its own label, a system code its catalog entry. */
export const reasonLabel = (domain: string, r: ReasonCatalogEntry) =>
  (i18n.locale === "en" ? r.label_en : r.label_ko) ?? r.label_ko ?? known(`import.reason.${domain}.${r.code}`, r.code);
