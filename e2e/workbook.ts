import ExcelJS from "exceljs";
import { rowRrn } from "./helpers/import-layouts";

/** Builds an employee roster workbook in memory: one sheet per company, header row first. */
export async function rosterXlsx(company: string, rows: (string | Date)[][]): Promise<Buffer> {
  const wb = new ExcelJS.Workbook();
  const sheet = wb.addWorksheet(company);
  // A new person is a name and a registration number: each row gets a made-up one, stable per employee number.
  sheet.addRow(["사번", "성명", "부서", "직위", "입사일", "주민등록번호"]);
  for (const r of rows) sheet.addRow([...r.slice(0, 5), ...Array(Math.max(0, 5 - r.length)).fill(""), rowRrn({ number: String(r[0] ?? ""), name: String(r[1] ?? "") }), ...r.slice(5)]);
  return Buffer.from(await wb.xlsx.writeBuffer());
}
