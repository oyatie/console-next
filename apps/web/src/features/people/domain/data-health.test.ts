// SPDX-License-Identifier: LicenseRef-Proprietary
import { describe, expect, test } from "vitest";
import { current, filledShare, next, openAt, rowKey, shownRows, type WorkRow } from "./data-health";

const row = (patch: Partial<WorkRow> & Pick<WorkRow, "field" | "employee_ids">): WorkRow => ({
  step: "RECORD",
  statutory: false,
  people_count: patch.employee_ids.length,
  first: { employee_id: patch.employee_ids[0] ?? "", name: "Kim" },
  ...patch,
});
const late = row({ step: "ENROLMENT", field: "rrn_missing", due_on: "2026-11-09", due_in_days: -1, employee_ids: ["a"] });
const soon = row({ step: "PAYDAY", field: "bank_account_missing", due_on: "2026-11-17", due_in_days: 7, employee_ids: ["a", "b", "c"] });
const later = row({ step: "PAYDAY", field: "bank_account_missing", due_on: "2026-11-25", due_in_days: 15, employee_ids: ["d"] });
const open = row({ step: "REGISTER", field: "address", employee_ids: ["a", "e"] });
const rows = [late, soon, later, open];

describe("what the list shows", () => {
  test("a pressed figure keeps its own group, and an unchecked step leaves the list", () => {
    const none = new Set<never>();
    expect(shownRows(rows, none, null)).toEqual(rows);
    expect(shownRows(rows, none, "overdue")).toEqual([late]);
    expect(shownRows(rows, none, "week")).toEqual([soon]);
    expect(shownRows(rows, none, "dated")).toEqual([late, soon, later]);
    expect(shownRows(rows, none, "undated")).toEqual([open]);
    expect(shownRows(rows, none, "complete")).toEqual([]);
    expect(shownRows(rows, new Set(["PAYDAY"] as const), null)).toEqual([late, open]);
  });

  test("the same detail due on two days is two rows", () => {
    expect(rowKey(soon)).not.toBe(rowKey(later));
  });

  test("a share is never rounded up to whole", () => {
    expect(filledShare(2116, 353)).toBe(83.3);
    expect(filledShare(20_000, 1)).toBe(99.9);
    expect(filledShare(20, 0)).toBe(100);
    expect(filledShare(0, 0)).toBe(100);
    expect(filledShare(3, 3)).toBe(0);
  });
});

describe("moving through people", () => {
  test("filling a detail leaves the next person in the pane", () => {
    const opened = openAt(rows, 1, 1)!;
    expect(current(rows, opened)).toMatchObject({ person: "b", at: 1, row: 1 });
    const filled = [late, { ...soon, employee_ids: ["a", "c"] }, later, open];
    expect(current(filled, opened)).toMatchObject({ person: "c", at: 1, row: 1 });
  });

  test("the last person of a row leads to the row after it, and nothing left closes the pane", () => {
    const last = openAt(rows, 1, 2)!;
    expect(current([late, { ...soon, employee_ids: ["a", "b"] }, later, open], last)).toMatchObject({ person: "d", key: rowKey(later) });
    const only = openAt(rows, 2)!;
    expect(current([late, soon, open], only)).toMatchObject({ person: "a", key: rowKey(open) });
    expect(current([], only)).toBeNull();
  });

  test("someone else's change above the open person keeps that person open", () => {
    expect(current([{ ...soon, employee_ids: ["b", "c"] }], openAt(rows, 1, 1))).toMatchObject({ person: "b", at: 0, row: 0 });
  });

  test("the next person is the next of the row, then the first of the next row", () => {
    expect(next(rows, openAt(rows, 1, 0)!)).toMatchObject({ person: "b" });
    expect(next(rows, openAt(rows, 1, 2)!)).toMatchObject({ person: "d" });
    expect(next(rows, openAt(rows, 3, 1)!)).toBeNull();
  });
});
