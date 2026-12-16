// SPDX-License-Identifier: LicenseRef-Proprietary
/** One worksheet of rows as an .xlsx file. Every string stays a text cell: a value that looks like a formula is never one. */
export async function xlsxBlob(sheetName: string, rows: readonly (readonly (string | number)[])[]): Promise<Blob> {
  const { default: ExcelJS } = await import("exceljs");
  const workbook = new ExcelJS.Workbook();
  const sheet = workbook.addWorksheet(sheetName, { views: [{ state: "frozen", ySplit: 1 }] });
  sheet.addRows(rows.map((r) => [...r]));
  const bytes = await workbook.xlsx.writeBuffer();
  return new Blob([new Uint8Array(bytes)], { type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" });
}
