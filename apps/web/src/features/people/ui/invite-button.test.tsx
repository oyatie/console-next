// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { InviteButton } from "./invite-button";

const me = vi.hoisted(() => ({ data: {} as unknown }));
vi.mock("@tanstack/react-router", () => ({ useNavigate: () => () => undefined }));
vi.mock("@tanstack/react-query", async original => ({ ...await original<typeof import("@tanstack/react-query")>(), useQuery: () => ({ ...me, isError: false }) }));
beforeAll(() => loadCatalog("en"));

const only = (...branches: string[]) => ({ kind: "branches", branches });
const all = { kind: "all" };
test.each([
  ["over the whole company", all, all, true],
  ["over the one company all their grants are for", only("a"), only("a"), true],
  ["over one company, beside a wider right to read people", only("a"), only("a", "b"), false],
  ["over one company, beside a right over everybody", only("a"), all, false],
  ["over a department, which reaches no workplace", only(), only(), false],
])("access management %s: the invite is offered where the server takes it", (_name, managed, reach, offered) => {
  me.data = { branch_scope: reach, capabilities: [{ feature: "user_manage", permission: "allow", org_wide: managed === all, scoped: managed !== all, branch_scope: managed }] };
  expect(renderToStaticMarkup(<InviteButton employeeId="p" />).includes(t("people.account.invite"))).toBe(offered);
});

test("somebody who also works elsewhere: who manages the account stands in place of the invite", () => {
  me.data = { branch_scope: all, capabilities: [{ feature: "user_manage", permission: "allow", org_wide: true, branch_scope: all }], works_elsewhere: true };
  expect(renderToStaticMarkup(<InviteButton employeeId="p" />)).toBe(`<span class="muted">${t("accounts.code.works_elsewhere_too")}</span>`);
  // Someone with an account already, or not answered yet: only the place is kept.
  expect(renderToStaticMarkup(<InviteButton employeeId="p" disabled />)).toContain(t("people.account.invite"));
});
