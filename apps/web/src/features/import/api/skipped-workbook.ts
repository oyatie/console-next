// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Fill } from "exceljs";
import { t } from "@console/i18n";
import { reasonFormWorkbook } from "../api";
import type { ImportOutcome, ImportPreview, ImportReport } from "../domain/contract";
import { addDays, isDate } from "../../../ui/date/days";
import { readDate } from "../domain/sheet-entry";
import { fieldLabel, outcomeLabel, refusalLabel } from "../present";

export type Skipped = NonNullable<ImportReport["skipped_rows"]>[number];
/** The file an apply read, while the page still holds it, with the columns it was read by. */
export type Uploaded = { file: Blob; preview: ImportPreview };

/** Why a row was left out, in words, with the column it is about. */
export const skippedReason = (r: Skipped) => {
  if (!r.reason_code) return outcomeLabel(r.outcome as ImportOutcome);
  const why = refusalLabel(r.reason_code);
  return r.refusal_field ? t("import.rows.refused", { field: fieldLabel(r.refusal_field), why }) : why;
};

/** A cell's value as typed: marked-up and linked text as plain text, and nothing for an error such as #N/A. */
const plain = (v: unknown): string | number | boolean | Date | null => {
  if (v === undefined || v === null) return null;
  if (typeof v !== "object" || v instanceof Date) return v as string | number | boolean | Date;
  if ("richText" in v) return (v.richText as { text: string }[]).map((part) => part.text).join("");
  return "text" in v ? plain(v.text) : null;
};
/** A date cell one day earlier, in a form the importer reads the same way; one it cannot read stays. */
const dayEarlier = (v: string | number | boolean | Date) => {
  if (v instanceof Date) return new Date(v.getTime() - 86_400_000);
  const text = String(v).normalize("NFKC").trim();
  const read = readDate(text);
  if (read && "iso" in read) return addDays(read.iso, -1);
  // A two-digit year stays one, for the base date to place; words between the numbers are the importer's to read.
  const [, y, m, d] = /^\D*(\d{4}|\d{2})\D+(\d{1,2})\D+(\d{1,2})\D*$/.exec(text) ?? /^(\d\d)(\d\d)(\d\d)$/.exec(text) ?? [];
  if (!y || !m || !d) return v;
  const day = `${y.padStart(4, "20")}-${m.padStart(2, "0")}-${d.padStart(2, "0")}`;
  return !isDate(day) ? v : y.length === 4 ? addDays(day, -1) : addDays(day, -1).slice(2).replaceAll("-", ".");
};
/**
 * The form's column holds the last working day: the first of the file's exit columns with a value is the one the import
 * read, a day earlier when it holds the day after. Two that disagree go together, for a person to say which is right. One
 * that may mean no exit goes with its heading: as a date alone under the form's, it would say the person left.
 */
function exitDate(columns: { label: string; open?: boolean; day: "last_day" | "day_after" | null; value: ReturnType<typeof plain> }[], { reason_code }: Skipped) {
  const filled = columns.flatMap((column) => (column.value === null || column.value === "" ? [] : [{ ...column, value: column.value }]));
  const text = (v: string | number | boolean | Date) => (v instanceof Date ? v.toISOString().slice(0, 10) : String(v));
  if (reason_code === "exit_dates_differ") return filled.map(({ value }) => text(value)).join(", ");
  const first = filled[0];
  const dates = filled.filter(({ value }) => /\d/.test(text(value)));
  if (first?.open && dates.length < columns.length) return filled.map(({ label, value }) => `${label} ${text(value)}`).join(", ");
  return !first ? null : first.day === "day_after" ? dayEarlier(first.value) : first.value;
}
/** The cell a correction is needed in, as spreadsheets mark one. */
const AT_FAULT: Fill = { type: "pattern", pattern: "solid", fgColor: { argb: "FFFFC7CE" } };

/**
 * The rows an apply left out, copied from the uploaded file into the form's own layout with the reason first: corrected
 * there, the file is uploaded as it is. Every imported column comes along; one the form has no column for goes after them.
 */
export async function skippedWorkbook({ file, preview }: Uploaded, rows: readonly Skipped[]): Promise<Blob> {
  const { default: ExcelJS } = await import("exceljs");
  const [from, form] = [new ExcelJS.Workbook(), new ExcelJS.Workbook()];
  await from.xlsx.load(await file.arrayBuffer());
  const blank = await reasonFormWorkbook();
  await form.xlsx.load(await blank.arrayBuffer());
  const roster = form.worksheets[0]!;
  // The form's marker sheet names each column's field, in order.
  const fields: string[] = [];
  form.getWorksheet("console_form")!.eachRow((r) => r.getCell(1).text === "column" && fields.push(r.getCell(2).text));
  /** The column of a field; one the form has none for goes after its own. */
  const at = (field: string) => {
    if (!fields.includes(field)) roster.getCell(1, fields.push(field)).value = fieldLabel(field);
    return fields.indexOf(field) + 1;
  };
  rows.forEach((skipped, i) => {
    const out = roster.getRow(i + 2);
    out.getCell(1).value = skippedReason(skipped);
    const sheet = from.getWorksheet(skipped.sheet);
    const read = preview.sheets.find((s) => s.name === skipped.sheet);
    const typed = (column: string) => {
      const source = sheet?.getCell(`${column}${skipped.row}`);
      return source ? plain(source.formula ? source.result : source.value) : null;
    };
    const exit = exitDate((read?.exit_columns ?? []).map((c) => ({ ...c, value: typed(c.column) })), skipped);
    if (exit !== null) out.getCell(at("exit_date")).value = exit;
    for (const { column, target } of read?.columns ?? []) {
      if (!target || target === "exit_date") continue;
      const value = typed(column);
      const cell = out.getCell(at(target));
      // Two columns of one field, such as two qualifications, share its cell.
      if (value !== null) cell.value = cell.value == null ? value : `${cell.text}, ${String(value)}`;
    }
    // Written once above the sheet's header, they belong to every row that names none of its own.
    for (const field of ["company", "workplace"] as const) {
      const text = read?.place?.[field];
      if (text) out.getCell(at(field)).value ??= text;
    }
    const fault = fields.indexOf(skipped.refusal_field ?? "") + 1;
    // A new style: cells of one format share theirs.
    if (fault) out.getCell(fault).style = { ...out.getCell(fault).style, fill: AT_FAULT };
  });
  return new Blob([new Uint8Array(await form.xlsx.writeBuffer())], { type: blank.type });
}
