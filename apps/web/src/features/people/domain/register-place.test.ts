// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { components } from "@console/api/schema";
import { nextNumber, placeOptions, resolvePlace, type PlaceOption } from "./register-place";

test("registration uses the server's first permitted placement date, including for a picked workplace", () => {
  const at = (placement_admits_from: string | null) => ({ id: "entity", current: { name: "법인", effective_from: "2026-10-24" }, workplaces: [{ id: "workplace", default_branch_id: "branch", placement_opens_on: "2026-10-24", placement_admits_from, current: { name: "본사", effective_from: "2026-10-24" } }] }) as unknown as components["schemas"]["LegalEntity"];
  const place = { unit: { id: "unit" }, workplaceId: "workplace" } as PlaceOption;
  expect(resolvePlace(place, [at("2020-03-02")], "")?.opensOn).toBe("2020-03-02");
  const picked = resolvePlace({ ...place, workplaceId: null }, [at("2020-03-02")], "workplace");
  expect(picked?.opensOn).toBe("2020-03-02");
  expect(picked?.site).toBe("본사");
  // The day the workplace was typed is no opening: until one is entered during setup, any start is taken.
  expect(resolvePlace(place, [at(null)], "")?.opensOn).toBeUndefined();
});

test("a grant narrower than the tenant offers only the places its structure shows; the whole tenant keeps an unplaced unit", () => {
  const unit = (id: string, kind: string, parentId: string | null) => ({ id, kind, parentId, status: "ACTIVE" }) as components["schemas"]["OrgUnitHead"];
  const units = [unit("site-a", "SITE", null), unit("team-a", "TEAM", "site-a"), unit("site-b", "SITE", null), unit("loose", "DEPARTMENT", null)];
  // The structure read stops at the grant's scope: legal entity A and its workplace only.
  const roots = [{ id: "le-a", kind: "LEGAL_ENTITY", children: [{ id: "wp-a", kind: "WORKPLACE", org_unit_id: "site-a", children: [{ id: "team-a", kind: "DEPARTMENT", children: [] }] }] }] as never;
  const ids = (tenantWide: boolean) => placeOptions(units, roots, [], null, tenantWide).map((o) => o.unit.id);
  expect(ids(false)).toEqual(["site-a", "team-a"]);
  expect(ids(true)).toEqual(["site-a", "team-a", "site-b", "loose"]);
});

test("the next employee number comes from the narrowest rule over the place, and from none without a rule", () => {
  const rule = (scope_kind: string, scope_id: string | null, next_number: string) => ({ scope_kind, scope_id, next_number }) as components["schemas"]["EmployeeNumberRule"];
  const rules = [rule("TENANT", null, "T-1"), rule("LEGAL_ENTITY", "le", "L-1"), rule("WORKPLACE", "wp", "W-1")];
  expect(nextNumber(rules, { workplaceId: "wp", entityId: "le" })).toBe("W-1");
  expect(nextNumber(rules, { workplaceId: "other", entityId: "le" })).toBe("L-1");
  expect(nextNumber(rules, undefined)).toBe("T-1");
  expect(nextNumber([], undefined)).toBeNull();
});
