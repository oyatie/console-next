import { describe, expect, it, test } from "vitest";
import type { ImportSheet } from "./contract";
import { answer, confirmingSaved, draftOf, draftProblem, mappingJson, rereadsSkipped, savedMappingSheets, sheetMapping, sheetsToMap, unsentAfter, type Answers } from "./mapping";
import type { ReviewItem } from "./contract";
import { filterQueue, heldAnswer, placeOf, resolveKind } from "./review";
import { initialPicks, withChoice } from "./steps";

const unread: ImportSheet = {
  name: "명부",
  status: "needs_mapping",
  rows: 40,
  header_candidates: [
    { row: 3, cells: [{ column: "A", label: "직원번호" }, { column: "B", label: "이름" }, { column: "C", label: "팀" }] },
    { row: 1, cells: [{ column: "A", label: "2026년 인사 명부" }] },
  ],
};
const read: ImportSheet = {
  name: "본사",
  status: "mapped",
  rows: 12,
  header_row: 2,
  columns: [{ column: "A", label: "사번", target: "employee_number", source: "catalog" }, { column: "B", label: "성명", target: "name", source: "remembered" }],
  header_candidates: [{ row: 4, cells: [{ column: "A", label: "x" }] }],
};

describe("sheet mapping", () => {
  it("starts an unread sheet at its likeliest header row with nothing mapped, and a read sheet as read", () => {
    expect(draftOf(unread)).toEqual({ header_row: 3, skip: false, two_digit_year_base: null, columns: [{ column: "A", label: "직원번호", target: null }, { column: "B", label: "이름", target: null }, { column: "C", label: "팀", target: null }] });
    expect(draftOf(read).columns.map((c) => c.target)).toEqual(["employee_number", "name"]);
  });

  it("needs a header row and a name column, and no field twice; a skipped sheet needs nothing", () => {
    const answered = (C: string | null) => draftOf(unread, undefined, { columns: { A: "employee_number", B: "name", C } });
    let d = draftOf(unread);
    expect(draftProblem({ ...d, header_row: null })).toBe("header");
    expect(draftProblem(d)).toBe("name");
    d = answered(null);
    expect(draftProblem(d)).toBeNull();
    expect(draftProblem(answered("name"))).toBe("duplicate");
    expect(draftProblem({ ...d, header_row: null, skip: true })).toBeNull();
  });

  it("takes qualifications from several columns (one per certificate) without calling it a duplicate", () => {
    const four: ImportSheet = { ...unread, header_candidates: [{ row: 3, cells: [{ column: "A", label: "Name" }, { column: "B", label: "Qualification 1" }, { column: "C", label: "Qualification 2" }] }] };
    const d = draftOf(four, undefined, { columns: { A: "name", B: "qualifications", C: "qualifications" } });
    expect(draftProblem(d)).toBeNull();
    expect(sheetMapping(d)).toEqual({ header_row: 3, columns: { A: "name", B: "qualifications", C: "qualifications" } });
  });

  it("moving the header row starts its columns over from that row's labels", () => {
    const moved = answer({ columns: { A: "name" } }, { header_row: 1 });
    expect(draftOf(unread, undefined, moved).columns).toEqual([{ column: "A", label: "2026년 인사 명부", target: null }]);
    expect(answer(moved, { columns: { A: "job" } })).toEqual({ header_row: 1, columns: { A: "job" } });
    // A row that a later reading offers no more is asked for again.
    expect(draftProblem(draftOf(read, undefined, { header_row: 7, columns: { A: "name" } }))).toBe("header");
  });

  it("sends every column of an edited sheet (null: not imported), or skip; nothing when no sheet was edited", () => {
    const d = draftOf(unread, undefined, { columns: { A: "employee_number", B: "name" } });
    expect(sheetMapping(d)).toEqual({ header_row: 3, columns: { A: "employee_number", B: "name", C: null } });
    expect(sheetMapping({ ...d, skip: true })).toEqual({ skip: true });
    expect(mappingJson({})).toBeUndefined();
    expect(JSON.parse(mappingJson({ 명부: { skip: true } })!)).toEqual({ sheets: { 명부: { skip: true } } });
    expect(sheetsToMap([unread, read, { ...read, name: "확인", status: "needs_mapping", needs_confirmation: true } as ImportSheet]).map((s) => s.name)).toEqual(["명부", "확인"]);
  });
});

const item = (over: Partial<ReviewItem>): ReviewItem => ({ id: "i", reason: "status_unmapped", blocking: true, sheet: "명부", rows: 1, ...over });

describe("review queue", () => {
  it("offers the control each served resolution needs", () => {
    const r = (decision: NonNullable<ReviewItem["resolution"]>["decision"], choices: string[] = []) => item({ resolution: { decision, key: "k", choices } });
    expect([r("status_map", ["ACTIVE"]), r("leave_type_map"), r("identity", ["p1", "new"]), r("exclusions"), r("unit_map"), r("workplace_map"), r("employment_type_map"), r("employee_numbers"), r("mapping"), item({})].map(resolveKind))
      .toEqual(["choices", "choices", "identity", "exclude", "unit", "workplace", "type", "number", "mapping", "info"]);
  });

  it("names the cell, else the row; says what the screen holds; shows blocking items alone on request", () => {
    expect(placeOf(item({ cell: "B14", row: 14 }))).toEqual({ sheet: "명부", cell: "B14" });
    expect(placeOf(item({ row: 9 }))).toEqual({ sheet: "명부", cell: "9" });
    const i = item({ value: "휴직중", resolution: { decision: "status_map", key: "휴직중", choices: ["ACTIVE", "ON_LEAVE"] } });
    expect(heldAnswer(initialPicks(), i)).toBeNull();
    expect(heldAnswer(withChoice(initialPicks(), "status_map", "휴직중", "ON_LEAVE"), i)).toBe("ON_LEAVE");
    const list = [i, item({ id: "j", blocking: false })];
    expect(filterQueue(list, "blocking")).toEqual([i]);
    expect(filterQueue(list, "all")).toHaveLength(2);
  });
});

// regression (r3:hire-18): a sheet skipped by an earlier import had no header read, so un-ticking the skip left the
// save closed ("머리글 행을 고르십시오") and the sheet unimportable; it is now read again with `skip: false`.
test("un-skipping a sheet that was never read sends skip: false, and the draft needs no header first", () => {
  const skipped = { name: "퇴사자", status: "skipped", rows: 0 } as ImportSheet;
  const d = { ...draftOf(skipped), skip: false };
  expect(rereadsSkipped(skipped, d)).toBe(true);
  expect(sheetMapping(d)).toEqual({ skip: false });
  expect(sheetMapping({ ...d, skip: true })).toEqual({ skip: true });
  expect(rereadsSkipped({ ...skipped, status: "needs_mapping" }, d)).toBe(false);
});

test("draftOf normalizes legacy disallowed restricted targets to null while keeping governed and ordinary targets", () => {
  const legacy: ImportSheet = {
    name: "Legacy",
    status: "mapped",
    rows: 2,
    header_row: 1,
    columns: [
      { column: "A", label: "name", target: "name", source: "catalog" },
      { column: "B", label: "rrn", target: "rrn", source: "catalog" },
      { column: "G", label: "BaseSalary", target: "job", source: "remembered" },
    ],
  };
  const d = draftOf(legacy);
  expect(d.columns).toEqual([
    { column: "A", label: "name", target: "name", source: "catalog" },
    { column: "B", label: "rrn", target: "rrn", source: "catalog" },
    { column: "G", label: "BaseSalary", target: null },
  ]);
  expect(draftProblem(d)).toBeNull();
});

describe("one confirmation for sheets the saved mapping covers", () => {
  const waiting = (name: string, sources: string[]): ImportSheet => ({
    name, status: "needs_mapping", needs_confirmation: true, rows: 3, header_row: 1,
    columns: [
      { column: "A", label: "Name", target: "name", source: sources[0]! },
      { column: "B", label: "Team", target: "org_unit", source: sources[1]! },
      { column: "C", label: "Memo", target: null, source: sources[2]! },
    ],
  });
  const saved = waiting("HQ", ["remembered", "remembered", "remembered"]);
  const form = waiting("Roster", ["form", "form", "form"]);
  const guessed = waiting("Branch", ["remembered", "catalog", "remembered"]);
  const byValues = waiting("New", ["remembered", "values", "remembered"]);

  it("offers only sheets every column of which a person already chose", () => {
    expect(savedMappingSheets([saved, form, guessed, byValues, read, unread]).map((s) => s.name)).toEqual(["HQ", "Roster"]);
    // A saved mapping without a name column is no confirmation to give.
    const nameless = { ...saved, columns: saved.columns!.map((c) => ({ ...c, target: c.target === "name" ? null : c.target })) };
    expect(savedMappingSheets([nameless])).toEqual([]);
  });

  it("confirms exactly what was read, every column with its target or left out, and keeps other answers", () => {
    const before = { Other: { skip: true } };
    expect(confirmingSaved(before, [saved])).toEqual({
      Other: { skip: true },
      HQ: { header_row: 1, columns: { A: "name", B: "org_unit", C: null } },
    });
  });
});

test("a two-digit-year base date goes with the sheet only when a hire or exit date column is mapped", () => {
  const d = { header_row: 5, skip: false, two_digit_year_base: "2026-12-14", columns: [{ column: "G", label: "Name", target: "name" }, { column: "M", label: "Hired", target: null }] };
  expect(sheetMapping(d)).toEqual({ header_row: 5, columns: { G: "name", M: null } });
  const hired = { ...d, columns: [d.columns[0]!, { ...d.columns[1]!, target: "hire_date" }] };
  expect(sheetMapping(hired)).toEqual({ header_row: 5, columns: { G: "name", M: "hire_date" }, two_digit_year_base: "2026-12-14" });
  expect(sheetMapping({ ...hired, two_digit_year_base: null })).toEqual({ header_row: 5, columns: { G: "name", M: "hire_date" } });
});

test("a held base date survives reopening the sheet and confirming saved mappings", () => {
  const sheet = { name: "Roster", status: "mapped", rows: 2, header_row: 5, needs_confirmation: true, source: "remembered", columns: [
    { column: "G", label: "Name", target: "name", source: "remembered" },
    { column: "M", label: "Hired", target: "hire_date", source: "remembered" },
    { column: "BD", label: "", target: null, source: "catalog" },
  ] } as unknown as ImportSheet;
  const held = { header_row: 5, columns: { G: "name", M: "hire_date", BD: null }, two_digit_year_base: "2026-12-14" };
  expect(draftOf(sheet, held).two_digit_year_base).toBe("2026-12-14");
  expect(savedMappingSheets([sheet]).map((s) => s.name)).toEqual(["Roster"]);
  expect(confirmingSaved({ Roster: held }, [sheet]).Roster).toEqual(held);
});

test("a column the operator maps reads as their pick, and the samples never leave with the mapping", () => {
  const s: ImportSheet = {
    name: "Synthetic", status: "mapped", rows: 1, header_row: 1, sample_rows: [2],
    columns: [{ column: "A", label: "Synthetic name", target: null, source: "catalog", samples: ["Synthetic sample"] }],
  };
  const d = draftOf(s, undefined, { columns: { A: "name" } });
  expect(d.columns[0]).toMatchObject({ target: "name", source: "operator", samples: ["Synthetic sample"] });
  expect(JSON.stringify(sheetMapping(d))).not.toContain("Synthetic sample");
});

test("an approval to read two-digit years whose day was cleared or refused holds the save, until it is unticked", () => {
  const d = { header_row: 5, skip: false, two_digit_year_base: "", columns: [{ column: "G", label: "Name", target: "name" }, { column: "M", label: "Hired", target: "hire_date" }] };
  expect(draftProblem(d)).toBe("yearBase");
  expect(draftProblem({ ...d, two_digit_year_base: "2026-12-14" })).toBeNull();
  expect(draftProblem({ ...d, two_digit_year_base: null })).toBeNull();
  // With no hire or exit date mapped the approval is not offered or sent, so it holds nothing.
  expect(draftProblem({ ...d, columns: d.columns.slice(0, 1) })).toBeNull();
});

test("a reading takes the answers it was made with, and no other", () => {
  const after = (own: Answers, by: Answers) => unsentAfter(new Map([["Roster", own]]), { Roster: by }).get("Roster");
  const made = { header_row: 1, columns: { A: "name", B: null }, two_digit_year_base: "2026-12-14" };
  expect(after({ columns: { B: null }, skip: false, header_row: 1, two_digit_year_base: "2026-12-14" }, made)).toBeUndefined();
  // Answered again, or for a column, a day or a leaving out that came after it was sent.
  expect(after({ columns: { A: "name", B: "phone" } }, made)).toMatchObject({ columns: { B: "phone" } });
  expect(after({ columns: { C: null } }, made)).toMatchObject({ columns: { C: null } });
  expect(after({ two_digit_year_base: "2026-12-01" }, made)).toMatchObject({ two_digit_year_base: "2026-12-01" });
  expect(after({ skip: true }, made)).toMatchObject({ skip: true });
  // Another row was chosen meanwhile: its columns are none of those that were read. Nor is a column of a sheet left out.
  expect(after({ header_row: 2, columns: { A: "name" } }, made)).toMatchObject({ header_row: 2, columns: { A: "name" } });
  expect(after({ skip: true, columns: { B: "phone" } }, { skip: true })).toEqual({ columns: { B: "phone" } });
  // Another sheet's reading, with an exit day answered for this one, holds nothing of it.
  expect(after({ columns: { A: "name" } }, {})).toMatchObject({ columns: { A: "name" } });
  expect(unsentAfter(new Map([["Roster", { skip: true }]]), { Other: { skip: true } }).get("Roster")).toMatchObject({ skip: true });
});
