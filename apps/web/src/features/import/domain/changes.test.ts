import { expect, test } from "vitest";
import { changedCells, withoutDepartment } from "./changes";

test("an update's cells and every deferred difference are listed; inserts and unchanged rows change no cell", () => {
  const rows = [
    { source_key: "a", sheet: "본사", row: 3, name: "김민준", outcome: "update", employee_number: "HJ-1", diff: [{ field: "position", from: "사원", to: "대리" }], deferred: [{ field: "org_unit", from: "인사팀", to: "생산팀", route: "lifecycle_transfer" }] },
    { source_key: "b", sheet: "본사", row: 4, name: "이서연", outcome: "insert", diff: [{ field: "job", to: "x" }] },
    { source_key: "c", sheet: "본사", row: 5, name: "박도윤", outcome: "unchanged" },
  ] as never;
  expect(changedCells(rows)).toEqual([
    { key: "a", number: "HJ-1", name: "김민준", field: "position", from: "사원", to: "대리" },
    { key: "a", number: "HJ-1", name: "김민준", field: "org_unit", from: "인사팀", to: "생산팀", route: "lifecycle_transfer" },
  ]);
});

test("a phone, an end date and a fact kept off the page are changed cells of the person on file", () => {
  const phone = { field: "phone", from: "010-••••-5678", to: "010-••••-0000" };
  const end = { field: "contract_end_date", from: null, to: "2028-03-03" };
  const rows = [{ source_key: "a", sheet: "S", row: 2, name: "A", outcome: "update", facts: [end, phone], staged_facts: ["address", "phone"] }] as never;
  expect(changedCells(rows)).toEqual([
    { key: "a", number: undefined, name: "A", ...end },
    { key: "a", number: undefined, name: "A", ...phone },
    { key: "a", number: undefined, name: "A", field: "address", staged: true },
  ]);
});

test("people coming in with no department are counted even when a workplace places them; former employees and updates are not", () => {
  const person = (org_unit_id: string | null, status = "ACTIVE") => ({ status, hire_date: "2024-01-02", migrated_former: false, workplace_id: "w-1", org_unit_id });
  const rows = [
    { source_key: "a", sheet: "S", row: 2, name: "A", outcome: "insert", new_person: person(null) },
    { source_key: "b", sheet: "S", row: 3, name: "B", outcome: "insert", new_person: person("u-1") },
    { source_key: "c", sheet: "S", row: 4, name: "C", outcome: "insert", new_person: person(null, "EXITED") },
    { source_key: "d", sheet: "S", row: 5, name: "D", outcome: "update" },
  ] as never;
  expect(withoutDepartment(rows)).toBe(1);
});
