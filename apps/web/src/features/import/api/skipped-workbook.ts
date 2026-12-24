// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Cell } from "exceljs";
import { reasonFormWorkbook } from "../api";
import type { ImportOutcome, ImportPreview, ImportReport } from "../domain/contract";
import { fieldLabel, outcomeLabel, refusalLabel } from "../present";

export type Skipped = NonNullable<ImportReport["skipped_rows"]>[number];
/** The file an apply read, while the page still holds it, with the columns it was read by. */
export type Uploaded = { file: Blob; preview: ImportPreview };

/** Why a row was left out, in words. */
export const skippedReason = (r: Skipped) => (r.reason_code ? refusalLabel(r.reason_code) : outcomeLabel(r.outcome as ImportOutcome));

/** What a cell holds, as typed: a formula's result, and marked-up text as plain text. */
const plain = (c: Cell) => {
  const v = c.formula ? c.result : c.value;
  return v !== null && typeof v === "object" && !(v instanceof Date) ? c.text : v;
};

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
  rows.forEach((skipped, i) => {
    const out = roster.getRow(i + 2);
    out.getCell(1).value = skippedReason(skipped);
    const sheet = from.getWorksheet(skipped.sheet);
    for (const { column, target } of preview.sheets.find((s) => s.name === skipped.sheet)?.columns ?? []) {
      if (!sheet || !target) continue;
      if (!fields.includes(target)) roster.getCell(1, fields.push(target)).value = fieldLabel(target);
      const value = plain(sheet.getCell(`${column}${skipped.row}`));
      const cell = out.getCell(fields.indexOf(target) + 1);
      // Two columns of one field, such as two qualifications, share its cell.
      if (value != null) cell.value = cell.value == null ? value : `${cell.text}, ${String(value)}`;
    }
  });
  return new Blob([new Uint8Array(await form.xlsx.writeBuffer())], { type: blank.type });
}
