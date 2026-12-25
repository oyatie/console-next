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

const book = async (sheets: Record<string, ExcelJS.CellValue[][]>) => {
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

const form = () => book({
  Roster: [["Why", "Name", "Number", "Legal entity", "Workplace", "Job"]],
  console_form: ["import_reason", "name", "employee_number", "company", "workplace", "job"].map((key) => ["column", key]),
});
const open = async (file: Blob) => {
  const read = new ExcelJS.Workbook();
  await read.xlsx.load(await file.arrayBuffer());
  return read.getWorksheet("Roster")!;
};
const mapped = (targets: (string | null)[], place?: object) =>
  ({ sheets: [{ name: "Ours", place, columns: targets.map((target, i) => ({ column: "ABCDEFG"[i], target })) }] }) as unknown as ImportPreview;

test("a formula or cell in error comes back blank, never as text the next upload would save", async () => {
  blank.read = form;
  const jobs: ExcelJS.CellValue[] = [
    { error: "#N/A" }, { formula: "1/0", result: { error: "#DIV/0!" } }, { formula: "A1", result: "Sales" }, { formula: "NOW()" } as ExcelJS.CellValue,
    { richText: [{ text: "Ac" }, { text: "counting" }] }, { text: "Support", hyperlink: "mailto:a@b.invalid" },
  ];
  const file = await book({ Ours: jobs.map((job, i) => [`Synthetic ${i}`, job]) });
  const rows = jobs.map((_, i) => ({ sheet: "Ours", row: i + 1, source_key: `k${i}`, outcome: "skipped" }));
  const sheet = await open(await skippedWorkbook({ file, preview: mapped(["name", "job"]) }, rows));
  expect(jobs.map((_, i) => sheet.getRow(i + 2).getCell(6).value)).toEqual([null, null, "Sales", null, "Accounting", "Support"]);
});

test("the reason names the column at fault and its cell is marked", async () => {
  blank.read = form;
  const file = await book({ Ours: [["Synthetic One", "0012"], ["Synthetic Two", null]] });
  const sheet = await open(await skippedWorkbook({ file, preview: mapped(["name", "employee_number"]) }, [
    { sheet: "Ours", row: 1, source_key: "a", outcome: "refused", reason_code: "identity_mismatch", refusal_field: "name" },
    { sheet: "Ours", row: 2, source_key: "b", outcome: "skipped" },
  ]));
  expect(sheet.getCell("A2").value).toBe(t("import.rows.refused", { field: fieldLabel("name"), why: t("import.refusal.identity_mismatch") }));
  const marked = (at: string) => sheet.getCell(at).fill?.type === "pattern";
  expect(["B2", "C2", "B3"].map(marked)).toEqual([true, false, false]);
});

test("a legal entity and workplace written once above the header come along on every row", async () => {
  blank.read = form;
  const file = await book({ Ours: [["Synthetic One", "Plant 2"], ["Synthetic Two", null]] });
  const rows = [1, 2].map((row) => ({ sheet: "Ours", row, source_key: `k${row}`, outcome: "skipped" }));
  const place = { company: "Synthetic Co.", workplace: "Plant 1" };
  const sheet = await open(await skippedWorkbook({ file, preview: mapped(["name", "workplace"], place) }, rows));
  expect([2, 3].map((row) => [4, 5].map((at) => sheet.getRow(row).getCell(at).value))).toEqual([["Synthetic Co.", "Plant 2"], ["Synthetic Co.", "Plant 1"]]);
});

test("a file's day after the last working day is written as the last working day the form asks for", async () => {
  blank.read = () => book({ Roster: [["Why", "Name", "Last day"]], console_form: ["import_reason", "name", "exit_date"].map((key) => ["column", key]) });
  const written = [new Date(Date.UTC(2026, 2, 1)), "2026. 3. 1.", 46082, "26.03.01", "260301", "2026y 3m 1d", "00.01.01", "soon", "26.13.01"];
  const file = await book({ Ours: written.map((day, i) => [`Synthetic ${i}`, day]) });
  const rows = written.map((_, i) => ({ sheet: "Ours", row: i + 1, source_key: `k${i}`, outcome: "skipped" }));
  const days = async (answer: string | null) => {
    const preview = mapped(["name", "exit_date"]);
    Object.assign(preview.sheets[0]!, { exit_columns: [{ column: "B", label: "Left on", day: answer }] });
    const sheet = await open(await skippedWorkbook({ file, preview }, rows));
    return written.map((_, i) => sheet.getRow(i + 2).getCell(3).value);
  };
  expect(await days("day_after")).toEqual([new Date(Date.UTC(2026, 1, 28)), "2026-02-28", "2026-02-28", "26.02.28", "26.02.28", "2026-02-28", "99.12.31", "soon", "26.13.01"]);
  expect(await days("last_day")).toEqual(written);
});

test("of two exit columns the one the import read is written, two dates that disagree together, and one that may mean no exit with its heading", async () => {
  blank.read = () => book({ Roster: [["Why", "Name", "Last day"]], console_form: ["import_reason", "name", "exit_date"].map((key) => ["column", key]) });
  const day = (text: string) => new Date(`${text}T00:00:00Z`);
  const file = await book({ Ours: [
    ["Synthetic One", day("2026-03-01"), "2026-02-28"],
    ["Synthetic Two", day("2026-03-01"), null],
    ["Synthetic Three", day("2026-03-31"), "2026-02-28"],
  ] });
  const preview = mapped(["name", "exit_date", "exit_date"]);
  Object.assign(preview.sheets[0]!, { exit_columns: [{ column: "C", label: "Last day", day: "last_day", open: false }, { column: "B", label: "Left on", day: "day_after", open: true }] });
  const rows = [1, 2, 3].map((row) => ({ sheet: "Ours", row, source_key: `k${row}`, outcome: "skipped", ...(row === 3 ? { reason_code: "exit_dates_differ" } : {}) }));
  const sheet = await open(await skippedWorkbook({ file, preview }, rows));
  expect([2, 3, 4].map((row) => sheet.getRow(row).getCell(3).value)).toEqual(["2026-02-28", "Left on 2026-03-01", "2026-02-28, 2026-03-31"]);
});
