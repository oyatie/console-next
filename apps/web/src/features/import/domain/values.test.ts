// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { ImportDryRun, ReviewItem } from "./contract";
import { valueGroups } from "./values";

const ask = (id: string, key: string, row: number, blocking = false): ReviewItem => ({
  id, reason: "company_unconfirmed", blocking, sheet: "Roster", row, field: "company", value: "Synthetic Co", rows: 1, candidates: [],
  resolution: { decision: "company_map", key, choices: [] },
});
const dry = (items: ReviewItem[]) => ({ rows: [], remembered: [], review: { items } }) as unknown as ImportDryRun;

test("one value row per answer key, covering every row that names it", () => {
  const [group] = valueGroups(dry([ask("r2", "synthetic co", 2), ask("r3", "synthetic co", 3, true), ask("r4", "other co", 4)]));
  expect(group!.rows.map((r) => [r.item.resolution!.key, r.item.rows, r.item.blocking])).toEqual([["synthetic co", 2, true], ["other co", 1, false]]);
  expect(group!.open).toBe(2);
});

test("the same text under two answer keys stays two rows", () => {
  const [group] = valueGroups(dry([ask("a", "synthetic co@entity-a", 2), ask("b", "synthetic co@entity-b", 3)]));
  expect(group!.rows).toHaveLength(2);
});

test("a remembered legal entity answer reads as the company the file named, not its answer key", () => {
  const remembered = (key: string) => ({ ...dry([]), remembered: [{ decision: "company_map", key }] }) as unknown as ImportDryRun;
  const [named] = valueGroups(remembered("28:Synthetic Unrelated Holdings:"));
  expect(named!.rows.map((r) => [r.remembered, r.item.value])).toEqual([[true, "Synthetic Unrelated Holdings"]]);
  const [numbered] = valueGroups(remembered("12:Synthetic Co:1234567890"));
  expect(numbered!.rows[0]!.item.value).toBe("Synthetic Co · 123-45-67890");
  const [onlyNumber] = valueGroups(remembered("0::1234567890"));
  expect(onlyNumber!.rows[0]!.item.value).toBe("123-45-67890");
});

test("an exit date answered before keeps its rows, says memory answered it and is not left to choose", () => {
  const exit = (row: number): ReviewItem => ({
    id: `r${row}`, reason: "exit_answered", blocking: false, sheet: "Roster", row, field: "exit_date", value: "2026-03-31", rows: 1,
    source_column: "Insurance ended", resolution: { decision: "exit_map", key: "Insurance ended", choices: ["last_day"] },
  });
  const answered = { ...dry([exit(2), exit(3)]), remembered: [{ decision: "exit_map", key: "Insurance ended" }] } as unknown as ImportDryRun;
  const [group] = valueGroups(answered);
  expect(group!.rows.map((r) => [r.remembered, r.item.rows])).toEqual([[true, 2]]);
  expect(group!.open).toBe(0);
});
