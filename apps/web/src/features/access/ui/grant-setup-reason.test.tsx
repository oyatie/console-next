// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import type { AccessGrant, Account } from "../api";
import { GrantChange } from "./grant-change";
import { GrantSheet } from "./grant-sheet";

const ctx = vi.hoisted(() => ({ setup: true }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { entities: [], items: [] } }) }));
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

test("in setup a grant, a change and a revoke ask no reason", () => {
  expect(sheet(true)).not.toContain(t("access.grant.reason"));
  expect(change(true)).not.toContain(t("access.grant.reason"));
});

test("after go-live a grant, a change and a revoke still ask the reason", () => {
  expect(sheet(false)).toContain(t("access.grant.reason"));
  expect(change(false)).toContain(t("access.grant.reason"));
});
