// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { moveKind, sides, worksiteChange } from "./move";

test.each([
  ["head-office", "head-office", "TRANSFER"],
  ["head-office", "branch-office", "relocate"],
  [null, "branch-office", "TRANSFER"],
  [undefined, "branch-office", "TRANSFER"],
  ["head-office", null, "TRANSFER"],
  ["head-office", undefined, "TRANSFER"],
  [null, null, "TRANSFER"],
] as const)("moveKind(%s, %s) = %s", (from, to, kind) => {
  expect(moveKind(from, to)).toBe(kind);
});

const now = { worksite_name: "Plant 1", worksite: "9 Hill Road" };
test.each([
  ["nothing typed", "  ", "1 Harbour Road", null],
  ["the place it is", " Plant 1 ", "", null],
  ["the place and address it is", "Plant 1", "9 Hill Road", null],
  ["another place leaves the old address behind", "Plant 2", "", { name: "Plant 2", address: null }],
  ["another address of the same place", "Plant 1", "11 Hill Road", { name: "Plant 1", address: "11 Hill Road" }],
])("a recorded place of work: %s", (_what, name, address, to) => {
  expect(worksiteChange(now, name, address)?.to ?? null).toEqual(to);
});

const act = { event_type: "TRANSFER", from_org_unit: "Sales", to_org_unit: "Sales" } as const;
test.each([
  ["the unit", { to_org_unit: "Support" }, { unit: true, place: null, from: "Sales", to: "Support" }],
  ["the place of work alone", { from_worksite_name: "Plant 1", to_worksite_name: "Plant 2" }, { unit: false, place: "name", from: "Plant 1", to: "Plant 2" }],
  ["a first place of work", { to_worksite_name: "Plant 2" }, { unit: false, place: "name", from: "—", to: "Plant 2" }],
  ["the address alone", { from_worksite_name: "Plant 1", to_worksite_name: "Plant 1", from_worksite_address: "9 Hill Road", to_worksite_address: "11 Hill Road" }, { unit: false, place: "address", from: "9 Hill Road", to: "11 Hill Road" }],
  ["both", { to_org_unit: "Support", from_worksite_name: "Plant 1", to_worksite_name: "Plant 2" }, { unit: true, place: "name", from: "Sales, Plant 1", to: "Support, Plant 2" }],
  ["the workplace, its people keeping their unit", { to_workplace_id: "w-2", from_worksite_name: "Plant 1", to_worksite_name: "Plant 2" }, { unit: true, place: "name", from: "Sales, Plant 1", to: "Sales, Plant 2" }],
])("a transfer says what it moved: %s", (_what, facts, said) => {
  expect(sides({ ...act, ...facts })).toEqual(said);
});
