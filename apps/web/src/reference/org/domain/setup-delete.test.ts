// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { components } from "@console/api/schema";
import { deletesAtOnce } from "./setup-delete";

type End = components["schemas"]["OrgUnitEndOptions"];
const end: End = { org_unit_id: "d", name: "Team", version: 1, phase: "SETUP", delete: { allowed: true }, dissolve: { allowed: true }, members: 0, people_ever: 0, units: 1, can_manage: true, held_by: null };
const head = { employee_id: "p", name: "Head", since: null, concurrent: false };

test("in setup a department nobody is in, with no sub-department, head or open change, is deleted at once", () => {
  expect(deletesAtOnce(end, {})).toBe(true);
});

test("anything its undo could not bring back, or that needs an answer, keeps the sheet", () => {
  // A transfer scheduled into it counts among its members.
  expect(deletesAtOnce({ ...end, members: 1 }, {})).toBe(false);
  expect(deletesAtOnce({ ...end, units: 2 }, {})).toBe(false);
  expect(deletesAtOnce({ ...end, held_by: { id: "c", code: "OC-1" } }, {})).toBe(false);
  expect(deletesAtOnce({ ...end, can_manage: false }, {})).toBe(false);
  expect(deletesAtOnce({ ...end, phase: "OPERATING" }, {})).toBe(false);
  expect(deletesAtOnce(end, { head })).toBe(false);
  expect(deletesAtOnce(end, { heads: [{ ...head, role: "ACTING" }] as never })).toBe(false);
});
