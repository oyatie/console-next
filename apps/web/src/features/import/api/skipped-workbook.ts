// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Cell, Fill } from "exceljs";
import { t } from "@console/i18n";
import { reasonFormWorkbook } from "../api";
import type { ImportOutcome, ImportPreview, ImportReport } from "../domain/contract";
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

/** A cell's value as typed: marked-up and linked text as plain text, and an error such as #N/A as the text it shows. */
const plain = (v: unknown): string | number | boolean | Date | null => {
  if (v === undefined || v === null) return null;
  if (typeof v !== "object" || v instanceof Date) return v as string | number | boolean | Date;
  if ("richText" in v) return (v.richText as { text: string }[]).map((part) => part.text).join("");
  return plain("text" in v ? v.text : "error" in v ? v.error : null);
};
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
  const at = (field: string, heading = fieldLabel(field)) => {
    if (!fields.includes(field)) roster.getCell(1, fields.push(field)).value = heading;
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
    // An exit column that is not headed as the form's own keeps its heading, for the next upload to ask about it: the
    // form's would say the person left on that day. Columns that were answered differently stay apart.
    const exits = new Map<string, number>();
    const exitAt = ({ label, day }: { label: string; day: string | null }) => {
      const same = JSON.stringify([label, day]);
      exits.set(same, (exits.get(same) ?? 0) + 1);
      return at(`${same}${exits.get(same)}`, label || t("importSheet.exit.unnamed"));
    };
    const faults: Cell[] = [];
    for (const { column, target } of read?.columns ?? []) {
      if (!target) continue;
      const value = typed(column);
      const exit = read?.exit_columns?.find((c) => c.column === column && c.asked);
      if (exit && value === null) continue;
      const cell = out.getCell(exit ? exitAt(exit) : at(target));
      if (value !== null && target === skipped.refusal_field) faults.push(cell);
      // Two columns of one field, such as two qualifications, share its cell.
      if (value !== null) cell.value = cell.value == null ? value : `${cell.text}, ${String(value)}`;
    }
    // Written once above the sheet's header, they belong to every row that names none of its own.
    for (const field of ["company", "workplace"] as const) {
      const text = read?.place?.[field];
      if (text) out.getCell(at(field)).value ??= text;
    }
    const fault = fields.indexOf(skipped.refusal_field ?? "") + 1;
    if (faults.length === 0 && fault) faults.push(out.getCell(fault));
    // A new style: cells of one format share theirs.
    for (const cell of faults) cell.style = { ...cell.style, fill: AT_FAULT };
  });
  return new Blob([new Uint8Array(await form.xlsx.writeBuffer())], { type: blank.type });
}
