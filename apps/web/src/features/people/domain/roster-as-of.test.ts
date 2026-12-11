// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { facetQueries, listQuery, prevMonthEnd, type RosterFilter } from "./roster";

const baseFilter: RosterFilter = {
  status: "current",
  review: [],
};

test("prevMonthEnd computes previous month end across year and leap boundaries", () => {
  expect(prevMonthEnd("2026-03-15")).toBe("2026-02-28");
  expect(prevMonthEnd("2024-03-01")).toBe("2024-02-29");
  expect(prevMonthEnd("2026-01-10")).toBe("2025-12-31");
});

test("listQuery and facetQueries thread as_of only when distinct from today", () => {
  const today = "2026-10-25";
  expect(listQuery(baseFilter, today).as_of).toBeUndefined();
  expect(listQuery({ ...baseFilter, asOf: today }, today).as_of).toBeUndefined();

  const withDate = listQuery({ ...baseFilter, asOf: "2026-06-30" }, today);
  expect(withDate.as_of).toBe("2026-06-30");

  const facets = facetQueries({ ...baseFilter, asOf: "2026-06-30" }, today);
  expect((facets.list as { as_of?: string }).as_of).toBe("2026-06-30");
  expect((facets.review as { as_of?: string }).as_of).toBe("2026-06-30");
});
