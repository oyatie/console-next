import { expect, test } from "vitest";
import { GRID_FIELDS, keepsOnPaste, parseTsv, readCell, refusedCells, rowState, shownText, shownValue } from "./grid";

const f = (k: string) => GRID_FIELDS.find((x) => x.key === k)!;
const SEX = { MALE: "남", FEMALE: "여" };

test("a typed cell reads as a value, a keep, or why it is not one", () => {
  expect(readCell(f("sex"), "여", SEX)).toEqual({ send: "FEMALE" });
  expect(readCell(f("sex"), "M?", SEX)).toEqual({ bad: "choice", suggest: undefined });
  // Emptied, a cell clears what is recorded; what everyone must have stays.
  for (const blank of ["  ", "∅"]) {
    for (const key of ["job", "sex", "address", "leave_base_date", "qualifications"]) expect(readCell(f(key), blank, SEX), key).toEqual({ send: null });
    for (const key of ["name", "hire_date", "birth_date", "employee_number", "employment_type"]) expect(readCell(f(key), blank, SEX), key).toEqual({ keep: true });
  }
  expect(readCell(f("hire_date"), "2026.10.12", SEX)).toEqual({ send: "2026-10-12" });
  expect(readCell(f("hire_date"), "2026-13-01", SEX)).toEqual({ bad: "date" });
  for (const day of ["2024. 3. 4.", "20240304"]) expect(readCell(f("hire_date"), day, SEX), day).toEqual({ send: "2024-03-04" });
  // Six digits name no century, so they are asked about, never read as a day of the year 2512.
  for (const digits of ["251224", "202512"]) expect(readCell(f("birth_date"), digits, SEX), digits).toEqual({ bad: "date" });
  expect(readCell(f("employment_type"), "계약", { REGULAR: "정규직", CONTRACT: "계약직" })).toEqual({ bad: "choice", suggest: "계약직" });
  expect(readCell(f("address"), "경기 평택시 고덕동 31", SEX)).toEqual({ send: { source: "MANUAL_UNVERIFIED", road_addr_part1: "경기 평택시 고덕동 31", si_nm: "경기", sgg_nm: "평택시" } });
  expect(readCell(f("address"), "고덕동 31", SEX)).toEqual({ bad: "address" });
  expect(readCell(f("address"), "••••경기 평택시 고덕동 31", SEX)).toEqual({ bad: "address" });
});

test("a spreadsheet copy splits into rows and cells; a row counts its changes, the cells it empties and its errors", () => {
  expect(parseTsv("a\tb\nc\td\n")).toEqual([["a", "b"], ["c", "d"]]);
  expect(rowState([{ send: "FEMALE" }, { keep: true }, { bad: "date" }], ["남", "x", ""], ["여", "", "2026-13-01"])).toEqual({ changed: 1, errors: 1, emptied: 0 });
  expect(rowState([{ send: null }, { send: "a" }, { send: null }], ["x", "", ""], ["", "a", ""])).toEqual({ changed: 2, errors: 0, emptied: 1 });
});

test("a quoted spreadsheet cell keeps embedded tabs, newlines and commas", () => {
  expect(parseTsv('"HR\tlead"\t"two\r\nlines"\r\n"HR, payroll"\t"a ""quote"""\r\n')).toEqual([
    ["HR\tlead", "two\r\nlines"], ["HR, payroll", 'a "quote"'],
  ]);
  expect(parseTsv("HR, payroll")).toEqual([["HR, payroll"]]);
});

test.each(["\n", "\r\n"])("an unclosed quote stays literal and keeps following rows (%j)", (newline) => {
  expect(parseTsv(`001\t"인사부\t김${newline}002\t재무팀\t이${newline}003\t영업팀\t박`)).toEqual([
    ["001", '"인사부', "김"], ["002", "재무팀", "이"], ["003", "영업팀", "박"],
  ]);
});

test.each(['"A" 팀', '인사 "A" 팀', '"A""B" 팀'])("quotes inside a literal cell survive: %s", (value) => {
  expect(parseTsv(`001\t${value}\t김`)).toEqual([["001", value, "김"]]);
});

test("an Excel-quoted cell decodes escaped quotes, tabs and newlines together", () => {
  expect(parseTsv('001\t"""A"" 팀\t인사\n담당"\t김\r\n002\t재무팀\t이')).toEqual([
    ["001", '"A" 팀\t인사\n담당', "김"], ["002", "재무팀", "이"],
  ]);
});

test("the check's values read as the grid shows them", () => {
  expect(shownText(f("address"), JSON.stringify({ road_addr_part1: "경기 평택시 고덕동 31", zip_no: null }), SEX)).toBe("경기 평택시 고덕동 31");
  expect(shownText(f("sex"), "FEMALE", SEX)).toBe(SEX.FEMALE);
  expect(shownText(f("address"), "not json", SEX)).toBe("not json");
  // A recorded birth date or address comes back as the server's mask and reads as it.
  expect(shownText(f("address"), "••••", SEX)).toBe("••••");
  expect(shownText(f("birth_date"), "••••-••-••", SEX)).toBe("••••-••-••");
});

test("a recorded value shown as the server's mask keeps it under a pasted block; an open value takes the paste", () => {
  expect(keepsOnPaste("••••-••-••")).toBe(true);
  expect(keepsOnPaste("Gyeonggi Pyeongtaek-si ••••")).toBe(true);
  expect(keepsOnPaste("")).toBe(false);
  expect(keepsOnPaste("Gyeonggi Pyeongtaek-si Godeok-dong 31")).toBe(false);
});

test("cells the server refused are kept per person and field; a refusal of the whole row names no cell", () => {
  const p = { rows: [
    { employee_id: "a", outcome: "REFUSED", code: "employee_number_in_use", refusals: [{ field: "employee_number", code: "employee_number_in_use", message: "" }, { field: "address", code: "address_invalid", message: "" }], fields: [] },
    { employee_id: "b", outcome: "REFUSED", code: "stale_record", refusals: [{ field: null, code: "stale_record", message: "" }], fields: [] },
    { employee_id: "c", outcome: "CHANGE", fields: [] },
  ] } as never;
  expect(refusedCells(p)).toEqual({ a: { employee_number: "employee_number_in_use", address: "address_invalid" }, b: {} });
});

test("the roster facts are grid columns: dates, codes and a list of names", () => {
  const BASIS = { HIRE_DATE: "By hire date", FISCAL_YEAR: "By fiscal year" };
  for (const k of ["nationality", "residence_status", "residence_end_date", "first_hire_date", "leave_base_date", "leave_settlement_basis", "work_arrangement", "qualifications", "severance_interim_date"]) {
    expect(f(k), k).toBeDefined();
    expect(f(k).cls, k).toBe("now");
  }
  expect(readCell(f("first_hire_date"), "2015.3.2", SEX)).toEqual({ send: "2015-03-02" });
  expect(readCell(f("leave_settlement_basis"), "By fiscal year", BASIS)).toEqual({ send: "FISCAL_YEAR" });
  expect(readCell(f("nationality"), "vn", SEX)).toEqual({ send: "VN" });
  expect(readCell(f("residence_status"), "e-9", SEX)).toEqual({ send: "E-9" });
  expect(readCell(f("qualifications"), "Forklift operator, Electrician\nElectrician", SEX)).toEqual({ send: ["Forklift operator", "Electrician"] });
  expect(readCell(f("qualifications"), "∅", SEX)).toEqual({ send: null });
  expect(shownText(f("qualifications"), JSON.stringify(["Forklift operator", "Electrician"]), SEX)).toBe("Forklift operator, Electrician");
  expect(shownValue(f("qualifications"), ["Forklift operator", "Electrician"], SEX)).toBe("Forklift operator, Electrician");
});
