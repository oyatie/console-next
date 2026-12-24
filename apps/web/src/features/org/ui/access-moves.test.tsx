// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test, vi } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { commitLabel } from "../../../ui/composer/actions";
import { AccessMoves } from "./access-moves";

type Move = components["schemas"]["OrgChangeAccessMove"];
const place = { kind: "DEPARTMENT" as const, nodeId: "ops", name: "Operations" };
const move = (extra: Partial<Move>): Move => ({ grantId: "g1", state: "UNDECIDED", accountId: "a1", accountName: "Park Jun", roleName: "Approver", unitId: "u1", unitName: "Packing", suggested: place, mayChoose: true, ...extra });
const read = vi.hoisted(() => ({ moves: [] as unknown[] }));
vi.mock("@tanstack/react-query", async (original) => ({ ...await original<typeof import("@tanstack/react-query")>(), useQuery: () => ({ data: { moves: read.moves }, error: null }) }));
const render = (moves: Move[]) => {
  read.moves = moves;
  return renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><AccessMoves id="c1" /></QueryClientProvider>);
};

beforeAll(() => loadCatalog("en"));

test("whoever may decide gets both ways out, none of them pressed, and cannot commit before choosing", () => {
  const html = render([move({})]);
  expect(html).toContain("Park Jun · Approver");
  expect(html).toContain(t("orgUnit.dissolve.grantRescope", { to: "Operations" }));
  expect(html).toContain(t("orgUnit.dissolve.grantEnd"));
  expect(html).not.toContain('aria-pressed="true"');
  expect(html).toMatch(new RegExp(`<button[^>]*disabled[^>]*>[^<]*${commitLabel({ kind: "orgAccess", mode: "assign" })}`));
});

test("somebody who only reads the change sees what was decided and no buttons", () => {
  const html = render([move({ state: "MOVES", to: place, mayChoose: false })]);
  expect(html).toContain("moves to Operations on the effective date");
  expect(html).not.toContain("<button");
});

test("the department is named only when the change closes more than one, and nothing is drawn without access", () => {
  expect(render([move({})])).not.toContain("Packing");
  expect(render([move({}), move({ grantId: "g2", unitId: "u2", unitName: "Support" })])).toContain("Park Jun · Approver · Packing");
  expect(render([])).toBe("");
});

test("once the department is closed the access has ended, so ending it on a date is not offered", () => {
  const html = render([move({ state: "NOT_MOVED", code: "undecided" })]);
  expect(html).toContain(t("orgChangeAccess.leave"));
  expect(html).not.toContain(t("orgUnit.dissolve.grantEnd"));
});

test("a choice kept earlier stays pressed instead of being said twice", () => {
  const html = render([move({ state: "ENDS" })]);
  expect(html).toMatch(new RegExp(`aria-pressed="true"[^>]*>${t("orgUnit.dissolve.grantEnd")}`));
  expect(html.split(t("orgUnit.dissolve.grantEnd"))).toHaveLength(2);
});
