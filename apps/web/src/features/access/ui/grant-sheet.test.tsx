// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import type { AccessGrant, AccessRole, Account } from "../api";
import { GrantSheet } from "./grant-sheet";

const state = vi.hoisted(() => ({ scope: { kind: "TENANT", include_descendants: true } as { kind: string; node_id?: string; include_descendants: boolean }, saved: undefined as ((out: { items: AccessGrant[]; operation_id: string }) => void) | undefined }));
vi.mock("@tanstack/react-query", () => ({ useQuery: () => ({ data: { entities: [] } }) }));
vi.mock("../../../lib/react/command", () => ({ useCommand: (opts: { invalidates?: unknown; onSuccess: typeof state.saved }) => {
  if (opts.invalidates) state.saved = opts.onSuccess;
  return { isPending: false, error: null };
} }));
vi.mock("../domain/grants", async (original) => ({ ...await original<typeof import("../domain/grants")>(),
  blankLine: (key: string) => ({ key, role_id: "r", scope: state.scope, end: "2099-12-31" }),
}));
vi.mock("./use-reasons", () => ({ useReasons: () => ({ codes: [] }) }));
vi.mock("../../../ui/sheet/sheet", () => ({ Sheet: ({ consequence }: { consequence: ReactNode }) => <>{consequence}</> }));
beforeAll(() => loadCatalog("ko"));

test.each(["", "   "])("a grant for blank name %j uses the shared fallback in its consequence and receipt", (display_name) => {
  const account = { id: "a", display_name, has_passkey: true } as Account;
  const onGranted = vi.fn();
  for (const setup of [true, false]) {
    const html = renderToStaticMarkup(<GrantSheet account={account} me="actor" ops="ops" cat={{ domains: [], levels: [], scope_kinds: [], reason_domain: "role_change" }} roles={[]} setup={setup} onClose={() => {}} onGranted={onGranted} />);
    expect(html).toContain(t("people.label.unnamed"));
    expect(html).not.toMatch(/>\s*님/);
    state.saved!({ items: [{ id: "g", account_id: account.id, enforcement: setup ? "PREPARED" : "ENFORCED" } as AccessGrant], operation_id: "operation" });
    const message = onGranted.mock.lastCall![0];
    expect(message).toBe(t("access.grant.done", { name: t("people.label.unnamed"), count: 1 }));
    expect(message).not.toMatch(/^\s*님/);
  }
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
