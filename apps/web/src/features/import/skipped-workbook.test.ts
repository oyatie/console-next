// SPDX-License-Identifier: LicenseRef-Proprietary
import ExcelJS from "exceljs";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { ImportPreview } from "./domain/contract";
import { fieldLabel } from "./present";
import { skippedWorkbook } from "./api/skipped-workbook";

const blank = vi.hoisted(() => ({ read: async () => new Blob() }));
vi.mock("./api", () => ({ reasonFormWorkbook: () => blank.read() }));
beforeAll(() => loadCatalog("ko"));

const book = async (sheets: Record<string, (string | number | Date | null)[][]>) => {
  const wb = new ExcelJS.Workbook();
  for (const [name, rows] of Object.entries(sheets)) wb.addWorksheet(name).addRows(rows);
  return new Blob([new Uint8Array(await wb.xlsx.writeBuffer())], { type: "xlsx" });
};

test("each row left out comes back whole under the form's columns, its reason first", async () => {
  blank.read = () => book({
    Roster: [["Why", "Name", "Number", "Hired", "Qualifications"]],
    console_form: [["console.employee_import_form", 5], ["roster", "Roster"], ["column", "import_reason", "Why"], ["column", "name", "Name"], ["column", "employee_number", "Number"], ["column", "hire_date", "Hired"], ["column", "qualifications", "Qualifications"]],
  });
  const hired = new Date(Date.UTC(2024, 2, 4));
  const file = await book({ Ours: [
    ["Our list", null, null, null, null, null, null],
    ["No.", "Who", "Licence", "Started", "Licence 2", "Team", "Our remark"],
    ["0012", "Synthetic One", "Welder", hired, "Forklift", "Night", "not mapped"],
    ["0013", "Synthetic Two", null, "2024-13-40", "Electrician", "Day", null],
  ] });
  const targets = ["employee_number", "name", "qualifications", "hire_date", "qualifications", "crew", null];
  const preview = { sheets: [{ name: "Ours", columns: targets.map((target, i) => ({ column: "ABCDEFG"[i], target })) }] } as unknown as ImportPreview;
  const out = await skippedWorkbook({ file, preview }, [
    { sheet: "Ours", row: 4, source_key: "b", outcome: "refused", reason_code: "identity_number_required" },
    { sheet: "Ours", row: 3, source_key: "a", outcome: "skipped" },
  ]);
  const read = new ExcelJS.Workbook();
  await read.xlsx.load(await out.arrayBuffer());
  const rows = read.getWorksheet("Roster")!.getSheetValues().slice(1).map((r) => (r as unknown[]).slice(1));
  expect(rows).toEqual([
    // A field the form has no column for keeps its cells, under a header the importer knows.
    ["Why", "Name", "Number", "Hired", "Qualifications", fieldLabel("crew")],
    [t("import.refusal.identity_number_required"), "Synthetic Two", "0013", "2024-13-40", "Electrician", "Day"],
    [expect.any(String), "Synthetic One", "0012", hired, "Welder, Forklift", "Night"],
  ]);
});
