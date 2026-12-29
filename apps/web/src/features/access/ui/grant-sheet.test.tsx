// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import type { AccessGrant, AccessRole, Account } from "../api";
import { exitOpens, managingOpens, recordsOpen } from "../present";
import { GrantReach } from "./grant-reach";
import { GrantSheet } from "./grant-sheet";

const state = vi.hoisted(() => ({ scope: { kind: "TENANT", include_descendants: true } as { kind: string; node_id?: string; include_descendants: boolean }, saved: undefined as ((out: { items: AccessGrant[]; operation_id: string }) => void) | undefined }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { entities: [], items: [] } }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: (opts: { invalidates?: unknown; onSuccess: typeof state.saved }) => {
  if (opts.invalidates) state.saved = opts.onSuccess;
  return { isPending: false, error: null };
} }));
vi.mock("../domain/grants", async (original) => ({ ...await original<typeof import("../domain/grants")>(),
  blankLine: (key: string) => ({ key, role_id: "r", scope: state.scope, end: "2099-12-31" }),
}));
vi.mock("./use-reasons", () => ({ useReasons: () => ({ codes: [] }) }));
vi.mock("../../../ui/sheet/sheet", () => ({ Sheet: ({ consequence, children }: { consequence: ReactNode; children: ReactNode }) => <>{consequence}{children}</> }));
vi.mock("@tanstack/react-router", () => ({ Link: ({ to, children }: { to: string; children: ReactNode }) => <span data-to={to}>{children}</span> }));
beforeAll(() => loadCatalog("ko"));

test.each(["", "   "])("a grant for blank name %j uses the shared fallback in its consequence and receipt", (display_name) => {
  const account = { id: "a", display_name, has_passkey: true } as Account;
  const onGranted = vi.fn();
  for (const setup of [true, false]) {
    const html = renderToStaticMarkup(<GrantSheet account={account} me="actor" ops="ops" cat={{ domains: [], levels: [], scope_kinds: [], reason_domain: "role_change" }} roles={[]} setup={setup} onClose={() => {}} onGranted={onGranted} />);
    expect(html).toContain(t("people.label.unnamed"));
    // A company without a role is led to adding one, not to an empty list of roles.
    expect(html).toContain(`data-to="/access/roles/new">${t("access.roles.create")}`);
    expect(html).not.toMatch(/>\s*님/);
    state.saved!({ items: [{ id: "g", account_id: account.id, enforcement: setup ? "PREPARED" : "ENFORCED" } as AccessGrant], operation_id: "operation" });
    const message = onGranted.mock.lastCall![0];
    expect(message).toBe(t("access.grant.done", { name: t("people.label.unnamed"), count: 1 }));
    expect(message).not.toMatch(/^\s*님/);
  }
});

test.each([["exit", ["view"], "exitOpens"], ["appointment", ["view", "edit"], "appointment"], ["hr_basic", ["view", "edit"], "records"], ["access", ["view", "edit"], "manages"], ["access", ["view"], null], ["hr_basic", ["view"], null], ["pay", ["view"], null]] as const)("a role with the %s line says before it is given what comes with it", (domain, levels, said) => {
  const account = { id: "a", display_name: "A", has_passkey: true } as Account;
  const role = { id: "r", name_ko: "R", lines: [{ domain, levels: [...levels] }] } as AccessRole;
  const html = renderToStaticMarkup(<GrantSheet account={account} me="actor" ops="ops" cat={{ domains: [], levels: [], scope_kinds: [], reason_domain: "role_change" }} roles={[role]} setup={false} onClose={() => {}} onGranted={() => {}} />);
  expect(html.includes(t("accessGrants.exit", { role: "R", opens: exitOpens(["view"], "TENANT") }))).toBe(said === "exitOpens");
  expect(html.includes(t("accessGrants.appointment"))).toBe(said === "appointment");
  expect(html.includes(t("accessGrants.records", { role: "R", opens: recordsOpen() }))).toBe(said === "records");
  expect(html.includes(t("accessGrants.manage", { role: "R", opens: managingOpens("TENANT") }))).toBe(said === "manages");
  expect(html.includes(t("accessGrants.manage.records"))).toBe(said === "manages");
});

test("managing logins asks for the HR record only where it works and nothing brings the record", () => {
  const says = (kind: "WORKPLACE" | "DEPARTMENT", ...domains: string[]) => renderToStaticMarkup(<GrantReach cat={{ domains: [], levels: [], scope_kinds: [], reason_domain: "role_change" }}
    roles={[{ id: "r", name_ko: "R", lines: domains.map((domain) => ({ domain, levels: ["view", "edit"] })) } as unknown as AccessRole]}
    lines={[{ key: "1", role_id: "r", scope: { kind, node_id: "n", include_descendants: true }, end: "2099-12-31" }]} />).includes(t("accessGrants.manage.records"));
  expect([says("WORKPLACE", "access"), says("WORKPLACE", "access", "hr_basic"), says("DEPARTMENT", "access"), says("WORKPLACE", "pay")]).toEqual([true, false, false, false]);
});

test("managing access names what it opens at a place, and what stays with a wider one", () => {
  const [grants, logins, roles] = (["grants", "logins", "roles"] as const).map((part) => t(`accessGrants.manage.${part}`));
  const [wide, above] = (["tenant_wide_roles", "accounts_from_workplace"] as const).map((code) => t(`accessCodes.caveat.${code}`));
  expect(managingOpens("TENANT")).toBe([grants, logins, roles].join(" · "));
  for (const kind of ["LEGAL_ENTITY", "WORKPLACE"] as const) expect(managingOpens(kind)).toBe([grants, logins, wide].join(" · "));
  expect(managingOpens("DEPARTMENT")).toBe([grants, above, wide].join(" · "));
});

test("an exit line names what each level opens, and the amounts only from a workplace upwards", () => {
  const [view, reason, notice, amounts, above] = (["view", "reason", "notice", "amounts", "amounts.above"] as const).map((part) => t(`accessGrants.exit.${part}`));
  const says = (...parts: (string | undefined)[]) => parts.join(" · ");
  for (const kind of ["TENANT", "LEGAL_ENTITY", "WORKPLACE", "DEPARTMENT"] as const) {
    expect(exitOpens(["view"], kind)).toBe(view);
    expect(exitOpens(["view", "approve"], kind)).toBe(says(view, reason));
    expect(exitOpens(["view", "edit"], kind)).toBe(kind === "DEPARTMENT" ? says(view, reason, notice) : says(view, reason, notice, amounts));
  }
  expect(exitOpens(["edit"])).toBe(says(view, reason, notice, above));
});

test("a department grant says that it assigns no schedule, a workplace grant and one that only decides do not", () => {
  const shown = (kind: string, level: "edit" | "approve") => {
    const roles = [{ id: "r", name_ko: "team", lines: [{ domain: "attendance", levels: ["view", level] }] }] as unknown as AccessRole[];
    state.scope = { kind, node_id: "n", include_descendants: true };
    return renderToStaticMarkup(<GrantSheet account={{ id: "a", display_name: "Kim", has_passkey: true } as Account} me="actor" ops="ops" cat={{ domains: [], levels: [], scope_kinds: [], reason_domain: "role_change" }} roles={roles} setup onClose={() => {}} onGranted={() => {}} />);
  };
  expect(shown("DEPARTMENT", "edit")).toContain(t("accessCodes.caveat.workplace_records"));
  expect(shown("DEPARTMENT", "approve")).not.toContain(t("accessCodes.caveat.workplace_records"));
  expect(shown("WORKPLACE", "edit")).not.toContain(t("accessCodes.caveat.workplace_records"));
});
