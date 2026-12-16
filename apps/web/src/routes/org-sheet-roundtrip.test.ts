// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, expect, test } from "vitest";
import ExcelJS from "exceljs";
import type { LegalEntity, OrgStructureNodeServed as Node } from "@console/api/pending";
import { i18n, loadCatalog, t } from "@console/i18n";
import { readXlsx } from "../lib/sheet-file";
import { xlsxBlob } from "../lib/sheet-write";
import { ORG_SHEET_COLUMNS, orgSheetRows } from "../reference/org/domain/org-sheet";
import { guessColumns, headerRow, readRows } from "../features/org-bulk/domain/columns";
import { importPlan } from "../features/org-bulk/domain/import-plan";
import { entityValues, openPicks, rowEntity, withDefaults, workplaceValues } from "../features/org-bulk/domain/values";
import { formulaCases } from "../../../../scripts/fixtures/spreadsheet-cases";

const node = (kind: Node["kind"], id: string, name: string, children: Node[] = [], more: Partial<Node> = {}): Node => ({ kind, id, name, headcount: 3, direct_headcount: 0, dispatched_headcount: 0, chips: [], children, ...more });
const level = (n: { kind: string }) => t(`structure.level.${n.kind === "LEGAL_ENTITY" ? "entity" : n.kind === "DEPARTMENT" ? "dept" : "site"}`);
const head = { employee_id: "P1", name: "Kim Head", since: null, concurrent: false };
// One legal entity certified (told by its registration number), one drafted by its name in setup.
const tree = [
  node("LEGAL_ENTITY", "E1", "Demo Co.", [node("WORKPLACE", "W1", "Head Office", [node("DEPARTMENT", "D1", "Sales HQ", [node("DEPARTMENT", "D2", "Sales 1", [], { code: "S-1", head })], { head })])]),
  node("LEGAL_ENTITY", "E2", "Demo Draft Co.", [node("WORKPLACE", "W2", "Plant", [node("DEPARTMENT", "D3", "=Quality")])]),
];
const certified = { id: "E1", needs_confirmation: false, current: { name: "Demo Co.", representatives: ["Lee Rep"] }, workplaces: [{ id: "W1", is_primary: true, registration_id: "R1" }], registrations: [{ id: "R1", brn: { value: "1234567890" } }] } as unknown as LegalEntity;
const drafted = { id: "E2", needs_confirmation: true, current: { name: "Demo Draft Co." }, workplaces: [], registrations: [], identity_problems: [{ field: "name", code: "legal_name_unconfirmed" }] } as unknown as LegalEntity;

// Two features meet here: the download is Home's, the import is the org sheet's. The form as Home writes it, read back
// by the org sheet import as it is, in either language, plans no change: every legal entity known by its number or its
// one name, every workplace and department linked, nothing asked and nothing refused.
afterAll(() => i18n.set("ko"));
test.each(["ko", "en"] as const)("the org sheet form the console downloads re-imports as it is, changing nothing (%s)", async (locale) => {
  await loadCatalog(locale);
  i18n.set(locale);
  const header = ORG_SHEET_COLUMNS.map((key) => t(`structureChart.sheet.${key}`));
  const blob = await xlsxBlob("Org", [header, ...orgSheetRows({ tenant_name: "Demo", phase: "SETUP", entities: tree, unplaced: [] }, [certified, drafted], level)]);
  const grid = (await readXlsx(await blob.arrayBuffer()))[0]!.rows;
  const at = headerRow(grid);
  const rows = readRows(grid, at, guessColumns(grid[at]!));
  expect(rows.find((r) => r.entity === "Demo Co.")?.brn).toBe("1234567890");
  const eItems = entityValues(rows, tree, [certified, drafted]);
  const ePicks = withDefaults(eItems, {});
  const items = [...eItems, ...workplaceValues(rows, tree, (r) => rowEntity(r, tree, ePicks, eItems))];
  const picks = withDefaults(items, {});
  // The head column a person reads is not the head employee number the import looks up, so it names no one to find.
  const heads = new Map([...new Set(rows.map((r) => r.head).filter(Boolean))].map((n) => [n, null] as const));
  const plan = importPlan(rows, tree, items, picks, heads);
  expect(openPicks(items, picks)).toBe(0);
  expect(plan.errors).toEqual([]);
  expect(plan.byEntity.flatMap((b) => b.rows.map((r) => `${r.name}:${r.status}`))).toEqual(["Head Office:link", "Sales HQ:link", "Sales 1:link", "Plant:link", "=Quality:link"]);
});

test("the org sheet form keeps every cell that looks like a formula as its text", async () => {
  const values = ["=Quality", '=HYPERLINK("https://evil.example")', ...formulaCases.map((c) => c.value)];
  const blob = await xlsxBlob("Org", [["name"], ...values.map((v) => [v])]);
  const wb = new ExcelJS.Workbook();
  await wb.xlsx.load(await blob.arrayBuffer());
  const cells = values.map((_, i) => wb.worksheets[0]!.getCell(`A${i + 2}`));
  // The xlsx keeps a line break as a line feed, so a carriage return reads back as one.
  const lines = (v: unknown) => String(v).replace(/\r\n?/g, "\n");
  expect(cells.map((c) => [c.type, lines(c.value)])).toEqual(values.map((v) => [ExcelJS.ValueType.String, lines(v)]));
});
