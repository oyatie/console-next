// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { AccessGrant, AccessRole, Account } from "../api";
import { GrantChange } from "./grant-change";
import { GrantSheet } from "./grant-sheet";
import { RoleDelete } from "./role-delete";

const ctx = vi.hoisted(() => ({ setup: true }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { entities: [], items: [], phase: ctx.setup ? "SETUP" : "OPERATING" } }) }));
vi.mock("@tanstack/react-router", () => ({ Link: () => null }));
vi.mock("../../../lib/react/command", () => ({ useCommand: () => ({ isPending: false, error: null, mutate: vi.fn() }) }));
vi.mock("./use-reasons", () => ({ useReasons: () => ({ codes: [] }) }));
vi.mock("./use-org-roots", () => ({ useOrgRoots: () => [] }));
vi.mock("./use-access-context", () => ({ useAccessContext: () => ({ accounts: [], roles: [], setup: ctx.setup }) }));
vi.mock("../../../ui/sheet/sheet", () => ({ Sheet: ({ children }: { children: ReactNode }) => <>{children}</> }));
vi.mock("../../../ui/dialog", () => ({ Dialog: ({ children }: { children: ReactNode }) => <>{children}</> }));
beforeAll(() => loadCatalog("ko"));

const account = { id: "a", display_name: "Sample Person", has_passkey: true } as Account;
const sheet = (setup: boolean) =>
  renderToStaticMarkup(<GrantSheet account={account} me="actor" ops="ops" cat={{ domains: [], levels: [], scope_kinds: [], reason_domain: "role_change" }} roles={[]} setup={setup} onClose={() => {}} onGranted={() => {}} />);
const grant = { id: "g", account_id: "a", role_id: "r", role_name_ko: "Role", scope: { kind: "TENANT", include_descendants: true }, valid_to: null } as unknown as AccessGrant;
const change = (setup: boolean) => {
  ctx.setup = setup;
  return renderToStaticMarkup(<GrantChange grant={grant} mode="revoke" onClose={() => {}} onDone={() => {}} />);
};

const role = { id: "r", name_ko: "Role", status: "ACTIVE", version: 1, holder_count: 0 } as unknown as AccessRole;
const retire = (setup: boolean) => {
  ctx.setup = setup;
  return renderToStaticMarkup(<RoleDelete role={role} onClose={() => {}} onDeleted={() => {}} />);
};

test("in setup a grant, a change, a revoke and a role's removal ask no reason", () => {
  expect(sheet(true)).not.toContain(t("access.grant.reason"));
  expect(change(true)).not.toContain(t("access.grant.reason"));
  expect(retire(true)).not.toContain(t("access.roles.delete.reason"));
});

test("after go-live a grant, a change, a revoke and a role's removal still ask the reason", () => {
  expect(sheet(false)).toContain(t("access.grant.reason"));
  expect(change(false)).toContain(t("access.grant.reason"));
  expect(retire(false)).toContain(t("access.roles.delete.reason"));
});

test("in setup a grant applies from setup unless the person picks go-live, so nothing is asked first", () => {
  const html = sheet(true);
  expect(html).toMatch(/<input[^>]*value="SETUP"[^>]*checked|<input[^>]*checked[^>]*value="SETUP"/);
  expect(html).not.toContain(t("access.grant.when.missing"));
});
