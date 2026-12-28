// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { components } from "@console/api/schema";
import { keepPlaces, pathTo, placesNamed, placeTree, type Place } from "./places";

type Entity = components["schemas"]["LegalEntity"];
const entity = (id: string, name: string, sites: [string, string][]) =>
  ({ id, current: { name }, workplaces: sites.map(([wp, site]) => ({ id: wp, current: { name: site } })) }) as unknown as Entity;
const dept = (id: string, name: string, parent_id: string | null, workplace_id: string | null, count: number, legal_entity_id: string | null = null) => ({ id, name, parent_id, workplace_id, legal_entity_id, count });
const entities = [entity("a", "Alpha", [["a1", "Seoul"], ["a2", "Busan"]]), entity("b", "Beta", [["b1", "Beta"]])];
const facets = {
  legal_entity: [{ value: "a", count: 9 }, { value: "b", count: 4 }],
  workplace: [{ value: "a1", count: 7 }, { value: "a2", count: 2 }, { value: "b1", count: 4 }],
  departments: [
    dept("d1", "Sales", null, "a1", 6), dept("d2", "Sales 1", "d1", "a1", 4), dept("d3", "Sales", null, "a2", 2),
    dept("d4", "Works", null, "b1", 3), dept("d5", "Lent", null, null, 1, "b"), dept("d6", "Elsewhere", null, "gone", 1),
  ],
};
const lines = (places: readonly Place[], depth = 0): string[] => places.flatMap(p => [`${"-".repeat(depth)}${p.name} ${p.count ?? ""}`.trim(), ...lines(p.children, depth + 1)]);

test("departments stand under their workplace, teams under their department, and no place stands twice", () => {
  const tree = placeTree(entities, facets);
  expect(lines(tree)).toEqual([
    "Alpha 9", "-Seoul 7", "--Sales 6", "---Sales 1 4", "-Busan 2", "--Sales 2",
    // Beta's one workplace is Beta: said once. A department with no known workplace stays reachable.
    "Beta 4", "-Works 3", "-Lent 1",
    "Elsewhere 1",
  ]);
  expect(pathTo(tree, "d2").map(p => p.name)).toEqual(["Alpha", "Seoul", "Sales", "Sales 1"]);
  expect(pathTo(tree, "wp:b1").map(p => p.id)).toEqual(["le:b"]);
  expect(pathTo(tree, "nobody")).toEqual([]);
});

test("without the departments (an older server) the tree is entities and workplaces", () => {
  expect(lines(placeTree(entities, { ...facets, departments: undefined }))).toEqual(["Alpha 9", "-Seoul 7", "-Busan 2", "Beta 4"]);
  expect(lines(placeTree(entities, undefined))).toEqual(["Alpha", "-Seoul", "-Busan", "Beta"]);
});

test("a filter changes the numbers and not the rows: a place it empties stays at 0", () => {
  const filtered = { legal_entity: [{ value: "a", count: 2 }], workplace: [{ value: "a2", count: 2 }], departments: [dept("d3", "Sales", null, "a2", 2), dept("d7", "Leavers", null, "a2", 1)] };
  const tree = placeTree(entities, filtered, keepPlaces(facets, filtered));
  expect(lines(tree)).toEqual([
    "Alpha 2", "-Seoul 0", "--Sales 0", "---Sales 1 0", "-Busan 2", "--Sales 2", "--Leavers 1",
    "Beta 0", "-Works 0", "-Lent 0",
    "Elsewhere 0",
  ]);
  // The filter dropped again: the same places in the same order, with one more.
  expect(pathTo(placeTree(entities, facets, keepPlaces(keepPlaces(facets, filtered), facets)), "d2").map(p => `${p.name} ${p.count}`)).toEqual(["Alpha 9", "Seoul 7", "Sales 6", "Sales 1 4"]);
  // Until the filter's counts are read no number is claimed.
  expect(lines(placeTree(entities, undefined, facets)).slice(0, 4)).toEqual(["Alpha", "-Seoul", "--Sales", "---Sales 1"]);
  // A place the whole list has nobody of may be outside the reader's range: no number is claimed for it.
  expect(lines(placeTree(entities, filtered, keepPlaces({ legal_entity: [{ value: "a", count: 9 }], workplace: [] }, filtered)))).toContain("Beta");
});

test("the chosen team stays under its department when a filter empties both", () => {
  // Renamed meanwhile. The server keeps the chosen place at 0 and leaves the empty one above it out, so it answers the team without a parent.
  const filtered = { legal_entity: [{ value: "a", count: 2 }], workplace: [{ value: "a2", count: 2 }], departments: [dept("d2", "Sales One", null, "a1", 0), dept("d3", "Sales", null, "a2", 2)] };
  const tree = placeTree(entities, filtered, keepPlaces(facets, filtered));
  expect(pathTo(tree, "d2").map(p => `${p.name} ${p.count}`)).toEqual(["Alpha 2", "Seoul 0", "Sales 0", "Sales One 0"]);
  expect(lines(tree).filter(line => line.endsWith("Sales One 0"))).toHaveLength(1);
});

test("a typed name finds places, closest first, and two of one name say where they are", () => {
  const tree = placeTree(entities, facets);
  expect(placesNamed(tree, "sales").map(p => `${p.label} ${p.count}`)).toEqual(["Seoul › Sales 6", "Busan › Sales 2", "Sales 1 4"]);
  expect(placesNamed(tree, "SALES1").map(p => p.id)).toEqual(["d2"]);
  expect(placesNamed(tree, "s")).toEqual([]);
  expect(placesNamed(tree, "nobody")).toEqual([]);
});
