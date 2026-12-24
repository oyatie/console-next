import { expect, test } from "vitest";
import type { components } from "@console/api/schema";
import { preview, previewChange, transfers, type PreviewNode } from "./preview";

type Unit = components["schemas"]["OrgUnitHead"];
const u = (id: string, kind: Unit["kind"], parentId: string | null, headcount = 0, status: Unit["status"] = "ACTIVE"): Unit =>
  ({ id, kind, name: id, parentId, status, effectiveFrom: "2026-01-01", headcount, updatedAt: "2026-01-01T00:00:00Z" });
const units = [u("co", "COMPANY", null, 99), u("hq", "SITE", "co"), u("hr", "DEPARTMENT", "hq", 1), u("ops", "DEPARTMENT", "hq", 4), u("rec", "TEAM", "hr", 2), u("old", "TEAM", "hr", 5, "DISSOLVED")];
const line = (n: PreviewNode) => `${n.id}:${n.count}${n.mark ? `:${n.mark}` : ""}${n.delta ? `:${n.delta > 0 ? "+" : ""}${n.delta}` : ""}`;
const show = (ns: PreviewNode[]) => ns.map((n) => [line(n), n.children.map(line)]);

test("create: the parent with its children, the new unit marked; dissolved units stay out", () => {
  const p = preview(units, { op: "CREATE_ORG_UNIT", kind: "TEAM", parentId: "hr", name: "edu" });
  expect(show(p.before)).toEqual([["hr:3", ["rec:2"]]]);
  expect(show(p.after)).toEqual([["hr:3", ["rec:2", "new:0:0:created"]]]);
});

test("move: both parents, the roll-up follows the moved unit", () => {
  const p = preview(units, { op: "MOVE_ORG_UNIT", orgUnitId: "rec", parentId: "ops" });
  expect(show(p.before)).toEqual([["hr:3", ["rec:2"]], ["ops:4", []]]);
  expect(show(p.after)).toEqual([["hr:1", []], ["ops:6", ["rec:2:moved"]]]);
});

test("dissolve keeps the unit in view, marked; a site's parent is the company root", () => {
  expect(show(preview(units, { op: "DISSOLVE_ORG_UNIT", orgUnitId: "rec" }).after)).toEqual([["hr:3", ["rec:2:dissolved"]]]);
  expect(show(preview(units, { op: "RENAME_ORG_UNIT", orgUnitId: "hq", name: "HQ" }).after)[0]![1]).toEqual(["hq:7:renamed"]);
});

test("reassign: the two units alone, with −n and +n", () => {
  const p = preview(units, { op: "REASSIGN_ORG_UNIT", fromOrgUnit: "rec", toOrgUnit: "ops", scope: { company: "co" } });
  expect(show(p.after)).toEqual([["rec:0:-2", []], ["ops:6:+2", []]]);
});

test("reassign up into the parent: the parent's roll-up stays, the chips still say who moves", () => {
  const p = preview(units, { op: "REASSIGN_ORG_UNIT", fromOrgUnit: "rec", toOrgUnit: "hr", scope: { company: "co" } });
  expect(show(p.after)).toEqual([["rec:0:-2", []], ["hr:3:+2", []]]);
});

test("a transfer of named people moves them alone, not everyone in the unit", () => {
  const p = preview(units, { op: "REASSIGN_ORG_UNIT", fromOrgUnit: "ops", toOrgUnit: "rec", scope: { company: "co" }, employeeIds: ["p1", "p2", "p3"] });
  expect(show(p.after)).toEqual([["ops:1:-3", []], ["rec:5:+3", []]]);
});

test("a whole change is one before and after: its ops replayed together under each parent they touch", () => {
  const p = previewChange(units, [
    { op: "REASSIGN_ORG_UNIT", fromOrgUnit: "ops", toOrgUnit: "hr", scope: { company: "co" }, employeeIds: ["p1", "p2", "p3"] },
    { op: "DISSOLVE_ORG_UNIT", orgUnitId: "ops" },
  ]);
  expect(show(p.before)).toEqual([["hq:7", ["hr:3", "ops:4"]]]);
  // Someone left in a dissolved unit has nowhere to go yet, and is still one of the site's people.
  expect(show(p.after)).toEqual([["hq:7", ["hr:6:+3", "ops:1:dissolved:-3"]]]);
});

test("a unit touched under another touched one is drawn once, inside it", () => {
  const deep = (ns: PreviewNode[]): unknown[] => ns.map((n) => (n.children.length ? [line(n), deep(n.children)] : line(n)));
  const p = previewChange(units, [
    { op: "DISSOLVE_ORG_UNIT", orgUnitId: "ops" },
    { op: "MOVE_ORG_UNIT", orgUnitId: "rec", parentId: "ops" },
  ]);
  expect(deep(p.before)).toEqual([["hq:7", [["hr:3", ["rec:2"]], "ops:4"]]]);
  expect(deep(p.after)).toEqual([["hq:7", ["hr:1", ["ops:6:dissolved", ["rec:2:moved"]]]]]);
});

test("the people a change transfers, by where they are now and where they go", () => {
  expect(transfers(units, [
    { op: "REASSIGN_ORG_UNIT", fromOrgUnit: "rec", toOrgUnit: "ops", scope: { company: "co" }, employeeIds: ["p1"] },
    { op: "REASSIGN_ORG_UNIT", fromOrgUnit: "ops", toOrgUnit: "hr", scope: { company: "co" } },
    { op: "RENAME_ORG_UNIT", orgUnitId: "hr", name: "HR" },
  ])).toEqual([
    { unit: "rec", count: 1, from: ["hr", "rec"], to: ["hq", "ops"] },
    { unit: "ops", count: 4, from: ["hq", "ops"], to: ["hq", "hr"] },
  ]);
});
