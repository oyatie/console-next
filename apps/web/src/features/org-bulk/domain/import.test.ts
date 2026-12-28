import { describe, expect, it, test } from "vitest";
import ExcelJS from "exceljs";
import type { OrgStructureNodeServed as Node } from "@console/api/pending";
import { columnsReady, guessColumns, headerRow, readRows, type HeaderWords, type SheetRow } from "./columns";
import { importPlan } from "./import-plan";
import { entityValues, openPicks, rowEntity, workplaceValues } from "./values";
import { readDelimited, readXlsx } from "../../../lib/sheet-file";

const WORDS: HeaderWords = {
  entity: ["회사", "법인"], workplace: ["근무지", "사업장"], path: ["본부", "부", "팀", "부서"],
  parent: ["상위부서"], code: ["부서코드"], head: ["팀장사번"], shift: ["교대조"],
};
const node = (kind: Node["kind"], id: string, name: string, children: Node[] = []): Node => ({ kind, id, name, headcount: 0, direct_headcount: 0, dispatched_headcount: 0, chips: [], children });
const ents = [
  node("LEGAL_ENTITY", "E1", "(주)새온정밀", [node("WORKPLACE", "W1", "서울 본사", [node("DEPARTMENT", "D1", "인사팀")]), node("WORKPLACE", "W2", "평택공장")]),
  node("LEGAL_ENTITY", "E2", "(주)새온물류", [node("WORKPLACE", "W3", "인천 본사")]),
];
const SHEET = [
  ["회사", "근무지", "본부", "부", "팀", "부서코드", "팀장사번", "비고"],
  ["새온정밀", "서울 본사", "경영지원본부", "", "인사팀", "HQ-HR", "00112", ""],
  ["(주)새온정밀", "서울 본사", "", "", "인사팀", "", "", ""],
  ["(주)새온정밀", "서울본사", "", "", "재무팀", "", "", ""],
  ["(주)새온정밀", "평택공장", "", "생산부", "생산1팀", "", "", ""],
  ["", "본사", "", "", "총무팀", "", "", ""],
  ["(주)새온물류", "천안센터", "", "", "운영팀", "", "", "11월 개설"],
  ["(주)새온물류", "", "", "", "배송팀", "", "", ""],
];

describe("files", () => {
  it("reads an .xlsx written by Excel's library, shared strings and gaps included", async () => {
    const wb = new ExcelJS.Workbook();
    const ws = wb.addWorksheet("부서");
    SHEET.forEach((r) => ws.addRow(r));
    wb.addWorksheet("빈 시트");
    const sheets = await readXlsx((await wb.xlsx.writeBuffer()) as ArrayBuffer);
    expect(sheets.map((s) => s.name)).toEqual(["부서", "빈 시트"]);
    expect(sheets[0]!.rows[1]!.slice(0, 5)).toEqual(["새온정밀", "서울 본사", "경영지원본부", "", "인사팀"]);
    expect(sheets[0]!.rows).toHaveLength(SHEET.length);
  });
  it("reads CSV with quotes and TSV by whichever delimiter the first line has more of", () => {
    expect(readDelimited('회사,근무지\n"(주)새온, 정밀","서울 ""본사"""\n')).toEqual([["회사", "근무지"], ["(주)새온, 정밀", '서울 "본사"']]);
    expect(readDelimited("회사\t근무지\r\nA\tB")).toEqual([["회사", "근무지"], ["A", "B"]]);
  });
  it("rejects a file that is not a workbook", async () => {
    await expect(readXlsx(new TextEncoder().encode("not a zip").buffer)).rejects.toThrow("not_xlsx");
  });
});

describe("columns and values", () => {
  const cols = guessColumns(SHEET[headerRow(SHEET)]!, WORDS);
  const rows = readRows(SHEET, 0, cols);
  it("maps known headers, names the ones it cannot keep and leaves the rest out", () => {
    expect(cols.map((c) => c.unsupported ?? c.role)).toEqual(["entity", "workplace", "path", "path", "path", "code", "head", "skip"]);
    expect(columnsReady(cols)).toBe(true);
    expect(rows[0]).toEqual(expect.objectContaining({ line: 2, entity: "새온정밀", workplace: "서울 본사", path: ["경영지원본부", "인사팀"], parent: "", code: "HQ-HR", head: "00112" }));
  });
  const eItems = entityValues(rows, ents);
  // Without the legal entity records there is no name to match against: every company value is asked.
  it("matches no legal entity before the legal entity records are read", () => {
    expect(eItems.map((i) => [i.value, i.match ?? i.problem])).toEqual([["새온정밀", "unknown"], ["(주)새온정밀", "unknown"], ["(주)새온물류", "unknown"]]);
  });
  const picks = { "e:(주)새온정밀": { to: "id", id: "E1" } as const, "e:(주)새온물류": { to: "id", id: "E2" } as const, "e:새온정밀": { to: "id", id: "E1" } as const };
  const wItems = workplaceValues(rows, ents, (r) => rowEntity(r, ents, picks, eItems));
  it("asks about a near miss, an ambiguous value and an unknown one; never guesses", () => {
    expect(wItems.map((i) => [i.value, i.match ?? i.problem, i.candidates.map((c) => c.id)])).toEqual([
      ["서울 본사", "W1", []],
      ["서울본사", "nearMiss", ["W1"]],
      ["평택공장", "W2", []],
      ["본사", "noEntity", []],
      ["천안센터", "unknown", []],
    ]);
    expect(openPicks(wItems, {})).toBe(3);
    expect(openPicks(wItems, { [wItems[1]!.key]: { to: "id", id: "W1" }, [wItems[3]!.key]: { to: "skip" }, [wItems[4]!.key]: { to: "create" } })).toBe(0);
  });
  it("plans per entity, links what exists, and splits the rows into applied, errors and left out", () => {
    const all = { ...picks, [wItems[1]!.key]: { to: "id", id: "W1" }, [wItems[3]!.key]: { to: "skip" }, [wItems[4]!.key]: { to: "create" } } as const;
    const p = importPlan(rows, ents, [...eItems, ...wItems], all);
    expect(p.lines).toEqual({ total: 7, apply: 5, error: 1, skipped: 1 });
    expect(p.errors).toEqual([{ line: 8, kind: "noWorkplace" }]);
    const e1 = p.byEntity.find((b) => b.entity.id === "E1")!.rows;
    expect(e1.map((r) => `${r.depth}:${r.name}:${r.status}`)).toEqual([
      "0:서울 본사:link", "1:경영지원본부:create", "2:인사팀:create", "1:인사팀:link", "1:재무팀:create", "0:평택공장:link", "1:생산부:create", "2:생산1팀:create",
    ]);
    expect(p.byEntity.find((b) => b.entity.id === "E2")!.rows.map((r) => `${r.name}:${r.status}`)).toEqual(["천안센터:create", "운영팀:create"]);
  });
});

describe("regression (r3 org-06): a parent column, the code and the head", async () => {
  const { orgOps } = await import("./ops");
  const BY_PARENT = [
    ["사업장", "부서", "상위부서", "부서코드", "팀장사번"],
    ["서울 본사", "총무팀", "", "GA", ""],
    ["서울 본사", "구매파트", "총무팀", "GA-P", "E-1"],
    ["서울 본사", "보안운영파트", "인사팀", "", ""],
    ["서울 본사", "고아파트", "없는팀", "", ""],
    ["서울 본사", "갑파트", "을파트", "", ""],
    ["서울 본사", "을파트", "갑파트", "", ""],
    ["서울 본사", "누구파트", "총무팀", "", "E-404"],
  ];
  const cols = guessColumns(BY_PARENT[0]!, WORDS);
  const rows = readRows(BY_PARENT, 0, cols);
  const eItems = entityValues(rows, ents);
  const items = [...eItems, ...workplaceValues(rows, ents, (r) => rowEntity(r, ents, {}, eItems))];
  const heads = new Map([["E-1", { id: "P1", name: "Kim" }], ["E-404", null]]);
  const p = importPlan(rows, ents, items, {}, heads);
  it("maps 상위부서, 부서코드 and 팀장사번 to roles the server keeps", () => {
    expect(cols.map((c) => c.role)).toEqual(["workplace", "path", "parent", "code", "head"]);
  });
  it("keeps the hierarchy from the sheet's own rows and from the chart", () => {
    const e1 = p.byEntity.find((b) => b.entity.id === "E1")!.rows;
    expect(e1.map((r) => `${r.depth}:${r.name}:${r.status}`)).toEqual(["0:서울 본사:link", "1:총무팀:create", "2:구매파트:create", "1:인사팀:link", "2:보안운영파트:create"]);
  });
  it("refuses by name a parent found nowhere, a loop and a head nobody has", () => {
    expect(p.errors).toEqual([
      { line: 5, kind: "noParent", name: "없는팀" },
      { line: 6, kind: "noParent", name: "갑파트" },
      { line: 7, kind: "noParent", name: "을파트" },
      { line: 8, kind: "headUnknown", name: "E-404" },
    ]);
  });
  it("sends the code and the head with the unit's own create", () => {
    const e1 = p.byEntity.find((b) => b.entity.id === "E1")!;
    const ops = orgOps({ kind: "entity", node: e1.entity }, e1.rows, {});
    expect(ops.map((o) => [o.name, (o as { code?: string }).code, (o as { head_employee_id?: string }).head_employee_id])).toEqual([
      ["총무팀", "GA", undefined], ["구매파트", "GA-P", "P1"], ["보안운영파트", undefined, undefined],
    ]);
  });
});

describe("regression: a file that lists its workplaces first", async () => {
  const { orgOps } = await import("./ops");
  const words: HeaderWords = { entity: ["Company"], workplace: ["Site"], path: ["Department"], parent: ["Above"], code: ["Code"], head: ["Head"], shift: ["Shift"] };
  const company = node("LEGAL_ENTITY", "E1", "Hanbit Co", [node("WORKPLACE", "W1", "Main"), node("WORKPLACE", "W2", "Plant")]);
  const plan = (sheet: string[][]) => {
    const rows = readRows(sheet, 0, guessColumns(sheet[0]!, words));
    const e = entityValues(rows, [company]);
    const items = [...e, ...workplaceValues(rows, [company], (r) => rowEntity(r, [company], {}, e))];
    return importPlan(rows, [company], items, {}).byEntity[0]!.rows;
  };
  const HEAD = ["Site", "Department", "Above", "Code", "Head"];
  it("puts every department under its own workplace", () => {
    const rows = plan([HEAD, ["Main", "", "", "", ""], ["Plant", "", "", "", ""], ["Main", "Finance", "", "", ""], ["Plant", "Production", "", "", ""], ["Main", "Production", "", "", ""], ["Plant", "Line 1", "Production", "", ""]]);
    expect(rows.map((r) => `${r.depth}:${r.name}:${r.status}`)).toEqual(["0:Main:link", "1:Finance:create", "1:Production:create", "0:Plant:link", "1:Production:create", "2:Line 1:create"]);
    const ops = orgOps({ kind: "entity", node: company }, rows, {}) as { ref: string; name: string; workplace_id?: string; parent_ref?: string }[];
    const at = (name: string, site: string) => ops.find((o) => o.name === name && o.workplace_id === site)!;
    expect(at("Finance", "W1")).toBeDefined();
    expect(ops.find((o) => o.name === "Line 1")!.parent_ref).toBe(at("Production", "W2").ref);
  });
  it("keeps the code and head of a department whose row comes after its teams'", () => {
    const rows = plan([HEAD, ["Main", "Buying", "General", "GA-P", ""], ["Main", "General", "", "GA", "E-1"]]);
    expect(rows.find((r) => r.name === "General")).toMatchObject({ code: "GA", head: "E-1" });
    expect(rows.find((r) => r.name === "Buying")).toMatchObject({ code: "GA-P" });
  });
});

describe("the same sheet again: heads and codes of units that stand already", async () => {
  const { orgOps, siteWrites } = await import("./ops");
  const { planCounts } = await import("./plan");
  const words: HeaderWords = { entity: ["Company"], workplace: ["Site"], path: ["Department"], parent: ["Above"], code: ["Code"], head: ["Head"], shift: ["Shift"] };
  const kim = { employee_id: "P1", name: "Kim", since: null, concurrent: false } as unknown as NonNullable<Node["head"]>;
  const unit = (id: string, name: string, more: Partial<Node> = {}): Node => ({ ...node("DEPARTMENT", id, name), version: 4, ...more });
  const company = (site: Partial<Node>, ...units: Node[]) => node("LEGAL_ENTITY", "E1", "Hanbit Co", [{ ...node("WORKPLACE", "W1", "Main", units), ...site }]);
  const heads = new Map([["1", { id: "P1", name: "Kim" }], ["2", { id: "P2", name: "Lee" }], ["9", null]]);
  const HEAD = ["Site", "Department", "Code", "Head"];
  const read = (root: Node, sheet: string[][], kept = new Set<string>(), found: typeof heads = heads) => {
    const rows = readRows([HEAD, ...sheet], 0, guessColumns(HEAD, words));
    const e = entityValues(rows, [root]);
    const items = [...e, ...workplaceValues(rows, [root], (r) => rowEntity(r, [root], {}, e))];
    const plan = importPlan(rows, [root], items, Object.fromEntries(items.filter((i) => !i.match).map((i) => [i.key, { to: "create" } as const])), found, kept);
    const entity = plan.byEntity[0];
    return { plan, rows: entity?.rows ?? [], ops: entity ? orgOps({ kind: "entity", node: root }, entity.rows, {}) : [] };
  };

  it("gives a department the head and code of its row, and keeps what the row does not name", () => {
    const root = company({}, unit("D1", "Finance"), unit("D2", "Sales", { code: "S", head: kim }));
    const { rows, ops } = read(root, [["Main", "Finance", "F", "2"], ["Main", "Sales", "S-1", ""]]);
    expect(ops).toEqual([
      { op: "SET_DETAILS", org_unit_id: "D1", expected_version: 4, code: "F", head_employee_id: "P2" },
      { op: "SET_DETAILS", org_unit_id: "D2", expected_version: 4, code: "S-1", head_employee_id: "P1" },
    ]);
    expect(planCounts(rows)).toMatchObject({ depts: 0, links: 1, changes: 2 });
  });
  it("finds nothing new where the unit has them already", () => {
    const root = company({}, unit("D2", "Sales", { code: "S", head: kim }));
    const { rows, ops } = read(root, [["Main", "Sales", "S", "1"]]);
    expect(ops).toEqual([]);
    expect(planCounts(rows)).toMatchObject({ links: 2, changes: 0 });
  });
  it("shows another head as a change from the present one, which can stay", () => {
    const root = company({}, unit("D2", "Sales", { code: "S", head: kim }));
    const sheet = [["Main", "Sales", "S-1", "2"]];
    expect(read(root, sheet).rows[1]!.changes).toEqual([
      { field: "head", from: { id: "P1", label: "Kim" }, to: { id: "P2", label: "Lee (2)" } },
      { field: "code", from: { id: "S", label: "S" }, to: { id: "S-1", label: "S-1" } },
    ]);
    const stays = read(root, sheet, new Set(["D2:head"]));
    expect(stays.ops).toEqual([{ op: "SET_DETAILS", org_unit_id: "D2", expected_version: 4, code: "S-1", head_employee_id: "P1" }]);
    const both = read(root, sheet, new Set(["D2:head", "D2:code"]));
    expect(both.ops).toEqual([]);
    expect(planCounts(both.rows)).toMatchObject({ links: 2, changes: 0 });
  });
  it("gives a workplace the head and code of its own row, a new one once it stands", () => {
    const root = company({ code: "M", head: kim });
    const { rows, ops } = read(root, [["Main", "", "M", "2"], ["Plant", "", "P", "1"]]);
    expect(ops).toEqual([]);
    const plant = rows.find((r) => r.name === "Plant")!;
    expect(siteWrites(rows, { [`wp${plant.at}`]: "W2" })).toEqual([
      { id: "W1", name: "Main", field: "head", from: "P1", to: "P2" },
      { id: "W2", name: "Plant", field: "head", from: null, to: "P1" },
      { id: "W2", name: "Plant", field: "code", from: null, to: "P" },
    ]);
    expect(planCounts(rows)).toMatchObject({ workplaces: 1, links: 0, changes: 1 });
  });
  it("names both rows that disagree on one unit's head or code, and takes neither", () => {
    const root = company({}, unit("D1", "Finance"), unit("D2", "Sales"));
    const { plan, ops } = read(root, [["Main", "Finance", "F", "1"], ["Main", "Sales", "S", "2"], ["Main", "Finance", "", "2"], ["Main", "Sales", "T", "2"], ["Main", "Finance", "F", ""]]);
    expect(plan.errors).toEqual([
      { line: 2, kind: "headTwice", name: "Finance", lines: [2, 4] },
      { line: 3, kind: "codeTwice", name: "Sales", lines: [3, 5] },
    ]);
    expect(plan.lines).toEqual({ total: 5, apply: 1, error: 4, skipped: 0 });
    expect(ops).toEqual([{ op: "SET_DETAILS", org_unit_id: "D1", expected_version: 4, code: "F", head_employee_id: null }]);
  });
  it("says nothing of a head that is not looked up yet", () => {
    const { plan, ops } = read(company({}, unit("D1", "Finance")), [["Main", "Finance", "", "1"]], new Set(), new Map());
    expect(plan.errors).toEqual([]);
    expect(ops).toEqual([]);
  });
});

describe("bulk edit", async () => {
  const { editLines } = await import("./bulk-edit");
  const rel = (insurer: "NPS" | "NHIS" | "EI" | "IACI", status: "ESTABLISHED" | "NOT_ESTABLISHED" | "ESTABLISHED_NUMBER_PENDING", version = 1) =>
    ({ insurer, status, version, effective_from: "2026-10-01", before_first_record: false, unit_mode: "OWN" }) as never;
  const all = (status: "ESTABLISHED" | "NOT_ESTABLISHED") => (["NPS", "NHIS", "EI", "IACI"] as const).map((i, n) => rel(i, status, n + 1));
  const rows = [
    { id: "a", name: "아산공장", entity: "E", insurance: [rel("NPS", "ESTABLISHED"), rel("NHIS", "ESTABLISHED"), rel("EI", "NOT_ESTABLISHED"), rel("IACI", "NOT_ESTABLISHED")], version: 1 },
    { id: "b", name: "부산영업소", entity: "E", insurance: all("NOT_ESTABLISHED"), version: 5 },
    { id: "c", name: "광주지점", entity: "F", insurance: [], version: 0 },
  ];
  it("changes only rows with no insurer already settled, and pins each to its insurance version", () => {
    const lines = editLines(rows, "LATER");
    expect(lines.map((l) => [l.name, l.before, l.change, l.expectedVersion])).toEqual([["아산공장", "MIXED", false, 1], ["부산영업소", "NOT_ESTABLISHED", true, 5], ["광주지점", "EMPTY", true, 0]]);
    expect(lines[1]!.insurers.every((i) => i.status === "ESTABLISHED_NUMBER_PENDING")).toBe(true);
    expect(editLines(rows, "NONE").map((l) => l.change)).toEqual([false, false, true]);
  });
  it("leaves a workplace alone whose insurance is planned already, and says so", () => {
    const [line] = editLines([{ ...rows[1]!, scheduled: [rel("NPS", "ESTABLISHED", 5)] }], "LATER");
    expect(line).toMatchObject({ change: false, planned: true, insurers: [] });
  });
});


test("default import words distinguish statutory workplaces from physical sites in either language", () => {
  expect(guessColumns(["법인", "사업장", "부서", "근무지", "지점"], undefined as unknown as HeaderWords).map((c) => c.role))
    .toEqual(["entity", "workplace", "path", "skip", "skip"]);
  expect(guessColumns(["company", "workplace", "department", "site", "branch"], undefined as unknown as HeaderWords).map((c) => c.role))
    .toEqual(["entity", "workplace", "path", "skip", "skip"]);
  expect(guessColumns(["사업소", "부서"]).map((c) => c.role)).toEqual(["workplace", "path"]);
});

describe("a department cell holding a path, as the org sheet's download writes it", () => {
  const demo = [node("LEGAL_ENTITY", "E9", "Demo Co.", [node("WORKPLACE", "W9", "Head Office", [node("DEPARTMENT", "D9", "Sales HQ")])])];
  const row = (line: number, path: string[], parent = ""): SheetRow => ({ line, entity: "Demo Co.", workplace: "Head Office", path, parent, code: "", head: "" });
  const rows = [row(2, ["Sales HQ > Sales 3"]), row(3, ["Sales 4"], "Sales HQ \u203a Sales 1"), row(4, ["Sales HQ", "Sales 1"])];
  const skipped = { ...row(5, ["Sales HQ > Sales 5"]), workplace: "Annex" };
  const eItems = entityValues(rows, demo);
  const items = [...eItems, ...workplaceValues(rows, demo, (r) => rowEntity(r, demo, {}, eItems))];
  const p = importPlan(rows, demo, items, {});
  it("refuses the row by that cell before anything is planned", () => {
    expect(p.errors).toEqual([
      { line: 2, kind: "pathInName", name: "Sales HQ > Sales 3" },
      { line: 3, kind: "pathInName", name: "Sales HQ \u203a Sales 1" },
    ]);
    expect(p.lines).toEqual({ total: 3, apply: 1, error: 2, skipped: 0 });
  });
  it("leaves a row the person left out alone, path or not", () => {
    const all = [...rows, skipped];
    const eAll = entityValues(all, demo);
    // Its new workplace is asked once its legal entity is answered.
    const ePicks = { [eAll[0]!.key]: { to: "id", id: "E9" } as const };
    const iAll = [...eAll, ...workplaceValues(all, demo, (r) => rowEntity(r, demo, ePicks, eAll))];
    const annex = iAll.find((i) => i.column === "workplace" && i.value === "Annex")!;
    const q = importPlan(all, demo, iAll, { ...ePicks, [annex.key]: { to: "skip" } });
    expect(q.errors.map((e) => e.line)).toEqual([2, 3]);
    expect(q.lines.skipped).toBe(1);
  });
  it("never plans a department named after a path", () => {
    const names = p.byEntity.flatMap((b) => b.rows.map((r) => r.name));
    expect(names).toEqual(["Head Office", "Sales HQ", "Sales 1"]);
  });
});

test("a path cell, as the org sheet's own download writes it, reads back as one department per level", () => {
  const demo = [node("LEGAL_ENTITY", "E9", "Demo Co.", [node("WORKPLACE", "W9", "Head Office", [node("DEPARTMENT", "D9", "Sales HQ")])])];
  const cols = [{ header: "entity", role: "entity" }, { header: "workplace", role: "workplace" }, { header: "dept", role: "path" }] as const;
  const rows = readRows([["entity", "workplace", "dept"], ["Demo Co.", "Head Office", "Sales HQ > Sales 3"], ["Demo Co.", "Head Office", "Sales HQ \u203a Sales 4"]], 0, [...cols]);
  expect(rows.map((r) => r.path)).toEqual([["Sales HQ", "Sales 3"], ["Sales HQ", "Sales 4"]]);
  const eItems = entityValues(rows, demo);
  const p = importPlan(rows, demo, [...eItems, ...workplaceValues(rows, demo, (r) => rowEntity(r, demo, {}, eItems))], {});
  expect(p.errors).toEqual([]);
  expect(p.byEntity.flatMap((b) => b.rows.map((r) => r.name))).toEqual(["Head Office", "Sales HQ", "Sales 3", "Sales 4"]);
});
