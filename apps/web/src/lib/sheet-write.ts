// SPDX-License-Identifier: LicenseRef-Proprietary
/** Minutes are written as a time of [h]:mm, so that a sheet can add them up past a day; a day as a date it can sort. */
export type SheetCell = string | number | { minutes: number } | { day: string };

const number = (c: Exclude<SheetCell, string | number>) => ("day" in c ? Date.parse(c.day) / 86_400_000 + 25_569 : c.minutes / 1440);
/** A Hangul syllable takes the room of two digits. */
const room = (c: SheetCell) => (typeof c === "object" ? 10 : [...String(c)].reduce((n, ch) => n + (ch.charCodeAt(0) > 0x1100 ? 2 : 1), 0));

/** One worksheet of rows as an .xlsx file. Every string stays a text cell: a value that looks like a formula is never one. */
export async function xlsxBlob(sheetName: string, rows: readonly (readonly SheetCell[])[]): Promise<Blob> {
  const { default: ExcelJS } = await import("exceljs");
  const workbook = new ExcelJS.Workbook();
  const sheet = workbook.addWorksheet(sheetName, { views: [{ state: "frozen", ySplit: 1 }] });
  sheet.addRows(rows.map((r) => r.map((c) => (typeof c === "object" ? number(c) : c))));
  const widths: number[] = [];
  rows.forEach((r, y) => r.forEach((c, x) => {
    widths[x] = Math.max(widths[x] ?? 9, Math.min(room(c) + 2, 40));
    if (typeof c === "object") sheet.getCell(y + 1, x + 1).numFmt = "day" in c ? "yyyy-mm-dd" : "[h]:mm";
  }));
  widths.forEach((width, x) => { sheet.getColumn(x + 1).width = width; });
  const bytes = await workbook.xlsx.writeBuffer();
  return new Blob([new Uint8Array(bytes)], { type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" });
}
