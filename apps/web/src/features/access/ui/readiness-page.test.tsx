// SPDX-License-Identifier: LicenseRef-Proprietary
// oxlint-disable react/forbid-elements -- The router mock preserves the rendered link's accessible name.
import type { ReactNode } from "react";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import type { AccessGrant } from "../api";
import { GrantsPage } from "./grants-page";
import { ReadinessPage } from "./readiness-page";

const state = vi.hoisted(() => ({ grants: [] as AccessGrant[], linked: false, whole: true }));
vi.mock("@tanstack/react-query", async original => ({ ...await original<typeof import("@tanstack/react-query")>(), useQuery: (query: object) => ({ data: JSON.stringify(query).includes("include_ended") ? state.grants : { items: state.grants }, isPending: false, isError: false }) }));
vi.mock("@tanstack/react-router", () => ({ Link: ({ children, to, params, search: _search, ...props }: { children: ReactNode; to: string; params?: Record<string, string>; search?: unknown }) => <a {...props} href={to.replace(/\$([A-Za-z]+)/g, (_, key: string) => params?.[key] ?? "")}>{children}</a> }));
vi.mock("./use-access-context", () => ({ useAccessContext: () => ({
  accounts: [
    { id: "a", display_name: "Namesake", sign_in_id: "worker1234@example.test", is_active: true, has_passkey: true },
    { id: "b", display_name: "Namesake", sign_in_id: "worker5678@example.test", is_active: true, has_passkey: true },
  ].map((a, i) => ({ ...a, ...(state.linked && { employee_id: `person-${i}`, employee_number: `E-${i}` }) })),
  cat: {}, accountsQ: { isFetching: false },
  ops: "ops", roles: [], setup: true,
  q: { data: true, isPending: false, error: null },
}) }));
vi.mock("../../../reference/authz/ui/use-can", () => ({ useCan: () => (feature: string, scope?: string) => feature === "user_manage" && scope === "tenant" && state.whole, useCompanyAccounts: () => state.whole, useMayInvite: () => true }));
vi.mock("./use-org-roots", () => ({ useOrgRoots: () => [] }));
vi.mock("./access-head", () => ({ AccessHead: () => null, AccessNavTabs: () => null }));
vi.mock("./access-requests", () => ({ AccessRequests: () => null }));
vi.mock("./grant-change", () => ({ GrantChange: () => null }));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => { state.grants = []; state.linked = false; state.whole = true; });

test("each account without a grant is linked by a name that tells it from its namesake", () => {
  const html = renderToStaticMarkup(<ReadinessPage />);
  expect(html).toContain(t("access.facts.no_grant", { count: 2 }));
  for (const [id, suffix] of [["a", "1234"], ["b", "5678"]]) expect(html).toMatch(new RegExp(`href="/access/people/${id}"[^>]*>Namesake · w••••${suffix}@example.test</a>`));
});

test("employees who never held a role are a number that opens the accounts list; one whose role was taken away is named", () => {
  state.linked = true;
  const html = renderToStaticMarkup(<ReadinessPage />);
  expect(html).toContain(`<a href="/people">${t("access.facts.employees_without_role", { count: 2 })}</a>`);
  state.grants = [{ id: "g", account_id: "a", role_id: "r", role_name_ko: "Officer", scope: { kind: "TENANT", include_descendants: true }, enforcement: "REVOKED" } as AccessGrant];
  const after = renderToStaticMarkup(<ReadinessPage />);
  expect(after).toContain(t("access.facts.grants_ended", { count: 1 }));
  expect(after).toMatch(/href="\/access\/people\/a"[^>]*>Namesake/);
  expect(after).toContain(t("access.facts.employees_without_role", { count: 1 }));
  expect(after, "a role that ended is in no list of what holds now").not.toContain("Officer");
  state.whole = false;
  const oneCompany = renderToStaticMarkup(<ReadinessPage />);
  expect(oneCompany).toContain(t("access.facts.employees_without_role", { count: 1 }));
  expect(oneCompany, "the list on them answers only for the whole company").not.toContain(`href="/people"`);
  for (const fact of ["before_sign_in", "grants_ended", "no_grant"] as const) expect(html).not.toContain(t(`access.facts.${fact}`, { count: 2 }));
});

test.each([["readiness", ReadinessPage], ["grants", GrantsPage]] as const)("%s rows retain separate, uniquely named person-card links for employee namesakes", (_name, Page) => {
  state.linked = true;
  state.grants = ["a", "b"].map((account_id, i) => ({
    id: `g-${i}`, account_id, account_display_name: "Namesake", account_active: true, account_has_passkey: true,
    role_id: "r", role_name_ko: "Reader", scope: { kind: "TENANT", include_descendants: true },
    valid_from: "2026-10-01T00:00:00Z", enforcement: "PREPARED", effective_in_setup: false,
    reason_code: "OTHER", granted_by: "ops", granted_at: "2026-10-01T00:00:00Z",
  }));
  const html = renderToStaticMarkup(<Page />);
  for (const i of [0, 1]) {
    const name = t("people.label.record", { name: `Namesake · E-${i}` });
    expect(html).toContain(`aria-label="${name}" href="/people/person-${i}"`);
    expect(html).toContain(`href="/access/people/${i === 0 ? "a" : "b"}"`);
  }
  expect(html).not.toMatch(/<a\b[^>]*>(?:(?!<\/a>)[\s\S])*<a\b/);
});
