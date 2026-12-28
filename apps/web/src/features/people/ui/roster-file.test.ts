// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import ExcelJS from "exceljs";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { xlsxBlob } from "../../../lib/sheet-write";
import { ALL_MATCHING } from "../../../ui/long-table/selection";
import { OPTIONAL_COLUMNS } from "../domain/columns";
import { columnHeading, FILE_COLUMNS, MOST_NAMED, offeredColumns, rosterFile, screenColumns, takenQuery } from "./roster-file";

const read = (path: string) => JSON.parse(readFileSync(new URL(`../../../../../../${path}`, import.meta.url), "utf8"));
const answer = (asked: string, ...rows: string[]) => [asked, ...rows].join("\r\n") + "\r\n";

beforeAll(() => loadCatalog("ko"));
afterAll(() => i18n.set("ko"));

test("the file has the columns of the screen, the placement in its two parts", () => {
  expect(screenColumns(OPTIONAL_COLUMNS, false)).toEqual(["company", "workplace", "org_unit", "position", "position_kind", "grade", "employment_type", "hire_date", "employment_status"]);
  expect(screenColumns(["hired", "entity"], false)).toEqual(["company", "hire_date"]);
  expect(screenColumns(OPTIONAL_COLUMNS, true)).toEqual(["company", "exit_date", "keep_until"]);
});

test("only somebody who edits people is offered the personal columns", () => {
  const more = offeredColumns(true, false).filter((c) => !offeredColumns(false, false).includes(c));
  expect(more).toEqual(["birth_date", "sex", "phone", "address"]);
  expect(offeredColumns(true, false)).not.toContain("keep_until");
});

test("the list opens in Excel with dates as dates, numbers as text and states in words", async () => {
  const file = rosterFile(["employment_type", "hire_date", "employment_status", "birth_date"], [{ id: "f1", label: "Locker", value_type: "INTEGER" }]);
  expect(file.asked).toBe("name,employee_number,employment_type,hire_date,employment_status,birth_date,rf:f1");
  const rows = file.rows(answer(file.asked, "'=Kim,0012,CONTRACT,2024-03-04,PRE_HIRE,1990-05-01,14", "Lee,,,,UNKNOWN,••••-••-••,"));
  const book = new ExcelJS.Workbook();
  await book.xlsx.load(await (await xlsxBlob("Staff", rows)).arrayBuffer());
  const sheet = book.worksheets[0]!;
  expect(sheet.getRow(1).values).toEqual([undefined, columnHeading("name"), ...(["employee_number", "employment_type", "hire_date", "employment_status", "birth_date"] as const).map(columnHeading), "Locker"]);
  const [name, number, type, hired, status, birth, own] = [1, 2, 3, 4, 5, 6, 7].map((c) => sheet.getCell(2, c).value);
  expect([name, number, type, status, own]).toEqual(["=Kim", "0012", t("enum.employmentType.CONTRACT"), t("enum.employeeStatus.PRE_HIRE"), 14]);
  expect([hired, birth]).toEqual([new Date("2024-03-04"), new Date("1990-05-01")]);
  expect(sheet.getCell("D2").numFmt).toBe("yyyy-mm-dd");
  // Wide enough for a whole date: a narrower column shows ####.
  expect(sheet.getColumn(4).width).toBeGreaterThanOrEqual(12);
  expect(sheet.getRow(3).values).toEqual([undefined, "Lee", "", "", "", "", "••••-••-••", ""]);
});

test("a passkey is asked for a file with somebody's birth date, sex, phone or address and for no other", () => {
  for (const c of ["birth_date", "sex", "phone", "address"] as const) expect(rosterFile(["company", c], []).personal, c).toBe(true);
  expect(rosterFile(FILE_COLUMNS.filter((c) => offeredColumns(false, true).includes(c)), []).personal).toBe(false);
});

test("the ticked people are taken by themselves, everybody else by what the list is narrowed to", () => {
  const query = { status: "ACTIVE", sort: "-name", as_of: "2026-12-01" };
  expect(takenQuery(query, { kind: "ids", ids: new Set(["a", "b"]) })).toEqual({ ids: "a,b", sort: "-name", as_of: "2026-12-01" });
  expect(takenQuery(query, { kind: "all", excluded: new Set(["a"]) })).toEqual({ ...query, exclude_ids: "a" });
  expect(takenQuery(query, ALL_MATCHING)).toEqual(query);
});
test("the most people one download names leave room in the address for the headers", () => {
  const ids = new Set(Array.from({ length: MOST_NAMED }, () => crypto.randomUUID()));
  expect(encodeURIComponent(takenQuery({}, { kind: "ids", ids }).ids!).length).toBeLessThan(8_000);
});

test("who left is listed with the last day and how long the record is kept", () => {
  const file = rosterFile(["company", "exit_date", "keep_until"], []);
  expect(file.asked).toBe("name,employee_number,company,exit_date");
  expect(file.rows(answer(file.asked, "Kim,1,Demo Co.,2026-03-31"))[1]).toEqual(["Kim", "1", "Demo Co.", { day: "2026-03-31" }, { day: "2029-04-01" }]);
});

test("an answer with other columns is never taken for the list", () => {
  expect(() => rosterFile(["company"], []).rows("company,name,employee_number\r\nDemo,Kim,1\r\n")).toThrow();
});

// The other half, the import of such a file, is backend/crates/hr/adapter-postgres/tests/import2/roster_excel.rs.
describe.each(["ko", "en"] as const)("the import knows every word of the file (%s)", (locale) => {
  const form = read("packages/i18n/src/catalogs/employee-import-form.json").columns as { key: string; label: Record<string, string>; options?: { values?: { code: string; ko?: string; label: Record<string, string> }[] } }[];
  const fields = read("backend/crates/hr/domain/data/employee.json").fields as { target: string; aliases: string[] }[];
  const match = (text: string) => text.toLowerCase().replace(/[\s_]/g, "");
  beforeAll(async () => {
    await loadCatalog(locale);
    i18n.set(locale);
  });

  test("headings", () => {
    for (const key of ["name", "employee_number", ...FILE_COLUMNS] as const) {
      if (key === "position_kind" || key === "grade" || key === "keep_until") continue;
      const known = [...form.filter((c) => c.key === key).flatMap((c) => Object.values(c.label)), ...fields.filter((f) => f.target === key).flatMap((f) => f.aliases)];
      expect(known.map(match), key).toContain(match(columnHeading(key)));
    }
  });

  test("states", () => {
    for (const key of ["employment_type", "employment_status"] as const) {
      const options = form.find((c) => c.key === key)!.options!.values!;
      const file = rosterFile([key], []);
      const written = file.rows(answer(file.asked, ...options.map((o) => `Kim,1,${o.code}`))).slice(1).map((r) => r[2]);
      options.forEach((o, i) => expect([o.code, o.ko, ...Object.values(o.label)], o.code).toContain(written[i]));
    }
  });
});
