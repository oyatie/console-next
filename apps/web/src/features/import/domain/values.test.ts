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
