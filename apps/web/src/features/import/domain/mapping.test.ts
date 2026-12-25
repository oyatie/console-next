import { describe, expect, it, test } from "vitest";
import type { ImportSheet } from "./contract";
import { confirmingSaved, draftOf, draftProblem, mappingJson, rereadsSkipped, savedMappingSheets, sheetMapping, sheetsToMap, withHeaderRow, withTarget } from "./mapping";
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
    let d = draftOf(unread);
    expect(draftProblem({ ...d, header_row: null })).toBe("header");
    expect(draftProblem(d)).toBe("name");
    d = withTarget(withTarget(d, "B", "name"), "A", "employee_number");
    expect(draftProblem(d)).toBeNull();
    expect(draftProblem(withTarget(d, "C", "name"))).toBe("duplicate");
    expect(draftProblem({ ...d, header_row: null, skip: true })).toBeNull();
  });

  it("takes qualifications from several columns (one per certificate) without calling it a duplicate", () => {
    const four: ImportSheet = { ...unread, header_candidates: [{ row: 3, cells: [{ column: "A", label: "Name" }, { column: "B", label: "Qualification 1" }, { column: "C", label: "Qualification 2" }] }] };
    const d = withTarget(withTarget(withTarget(draftOf(four), "A", "name"), "B", "qualifications"), "C", "qualifications");
    expect(draftProblem(d)).toBeNull();
    expect(sheetMapping(d)).toEqual({ header_row: 3, columns: { A: "name", B: "qualifications", C: "qualifications" } });
  });

  it("moving the header row starts its columns over from that row's labels", () => {
    const d = withHeaderRow(unread, withTarget(draftOf(unread), "B", "name"), 1);
    expect(d.columns).toEqual([{ column: "A", label: "2026년 인사 명부", target: null }]);
  });

  it("sends every column of an edited sheet (null: not imported), or skip; nothing when no sheet was edited", () => {
    const d = withTarget(withTarget(draftOf(unread), "B", "name"), "A", "employee_number");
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
  expect(sheetMapping(withTarget(d, "M", "hire_date"))).toEqual({ header_row: 5, columns: { G: "name", M: "hire_date" }, two_digit_year_base: "2026-12-14" });
  expect(sheetMapping({ ...withTarget(d, "M", "hire_date"), two_digit_year_base: null })).toEqual({ header_row: 5, columns: { G: "name", M: "hire_date" } });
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
  const d = withTarget(draftOf(s), "A", "name");
  expect(d.columns[0]).toMatchObject({ target: "name", source: "operator", samples: ["Synthetic sample"] });
  expect(JSON.stringify(sheetMapping(d))).not.toContain("Synthetic sample");
});

test("an approval to read two-digit years whose day was cleared or refused holds the save, until it is unticked", () => {
  const d = { header_row: 5, skip: false, two_digit_year_base: "", columns: [{ column: "G", label: "Name", target: "name" }, { column: "M", label: "Hired", target: "hire_date" }] };
  expect(draftProblem(d)).toBe("yearBase");
  expect(draftProblem({ ...d, two_digit_year_base: "2026-12-14" })).toBeNull();
  expect(draftProblem({ ...d, two_digit_year_base: null })).toBeNull();
  // With no hire or exit date mapped the approval is not offered or sent, so it holds nothing.
  expect(draftProblem(withTarget(d, "M", null))).toBeNull();
});

test("the exit column's question holds the save until it is answered, and the answer goes with the sheet while that column is mapped", () => {
  const exit_day = { label: "Left on", column: "C", name: "Synthetic One", date: "2026-03-01", day_before: "2026-02-28", answer: null };
  const asked: ImportSheet = {
    name: "Staff", status: "needs_mapping", needs_confirmation: true, rows: 3, header_row: 1, exit_day,
    columns: [{ column: "A", label: "Name", target: "name", source: "remembered" }, { column: "C", label: "Left on", target: "exit_date", source: "remembered" }],
  };
  const d = draftOf(asked);
  expect(draftProblem(d)).toBe("exitDay");
  // Not among the sheets one button confirms as they were read, until the answer is known.
  expect(savedMappingSheets([asked])).toEqual([]);
  const known: ImportSheet = { ...asked, exit_day: { ...exit_day, answer: "day_after" } };
  expect(savedMappingSheets([known])).toEqual([known]);
  expect(draftProblem(draftOf(known))).toBeNull();
  expect(confirmingSaved({}, [known]).Staff).toEqual({ header_row: 1, columns: { A: "name", C: "exit_date" }, exit_day: { C: "day_after" } });
  const left = withTarget(d, "C", null);
  expect(draftProblem(left)).toBeNull();
  expect(sheetMapping(left)).toEqual({ header_row: 1, columns: { A: "name", C: null } });
});

test("a sheet may have two exit columns, and an answer stays with the column it was given for", () => {
  const exit_day = { label: "Retired", column: "D", name: "Synthetic One", date: "2026-03-01", day_before: "2026-02-28", answer: "last_day" as const };
  const sheet: ImportSheet = {
    name: "Staff", status: "needs_mapping", rows: 3, header_row: 1, exit_day, header_candidates: [{ row: 2, cells: [{ column: "D", label: "Synthetic" }] }],
    columns: [["A", "Name", "name"], ["C", "Left on", "exit_date"], ["D", "Retired", "exit_date"]].map(([column, label, target]) => ({ column: column!, label: label!, target: target!, source: "catalog" as const })),
  };
  const d = draftOf(sheet, { exit_day: { C: "day_after" } });
  expect(draftProblem(d)).toBeNull();
  expect(sheetMapping(d).exit_day).toEqual({ C: "day_after", D: "last_day" });
  expect(sheetMapping(withTarget(d, "C", null)).exit_day).toEqual({ D: "last_day" });
  // Another header row has other columns: no answer goes with them.
  expect(sheetMapping(withTarget(withHeaderRow(sheet, d, 2), "D", "exit_date")).exit_day).toBeUndefined();
});
