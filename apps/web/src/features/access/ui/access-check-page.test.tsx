// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { queryPath } from "../../../lib/query";
import type { AccessEffective, AccessGrant, Account } from "../api";
import { AccessCheckBreakdown } from "./access-check-breakdown";
import { AccessCheckPage } from "./access-check-page";

const toggleState = vi.hoisted(() => ({ analyzer: false }));
vi.mock("../../../lib/release-toggles", () => ({
  released: (name: string) => name === "access-analyzer" && toggleState.analyzer,
  useReleaseToggle: (name: string) => name === "access-analyzer" && toggleState.analyzer,
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: ReactNode; to: string }) => <span data-to={to}>{children}</span>,
}));
vi.mock("../../../reference/authz/ui/access-gate", async (original) => ({
  ...(await original<typeof import("../../../reference/authz/ui/access-gate")>()),
  AccessGate: ({ children }: { children: ReactNode }) => <>{children}</>,
}));
vi.mock("./access-head", () => ({ AccessNavTabs: () => <nav data-access-tabs /> }));
vi.mock("./use-reasons", () => ({ useReasons: () => ({ codes: [{ code: "PROMOTION_OR_REASSIGNMENT", label: "Role Assignment" }] }) }));
vi.mock("../../../lib/react/command", () => ({
  useCommand: () => ({ mutate: vi.fn(), isPending: false, error: null }),
}));

const sampleAccounts = [
  { id: "acc-1", display_name: "Kim Manager", employee_number: "E-100", employee_org_unit: "HR Team", has_passkey: true, is_active: true },
  { id: "acc-ops", display_name: "Ops Lead", has_passkey: true, is_active: true, is_tenant_ops: true },
] as unknown as Account[];

const sampleGrants: AccessGrant[] = [
  {
    id: "g-1",
    account_id: "acc-1",
    account_display_name: "Kim Manager",
    account_active: true,
    account_has_passkey: true,
    role_id: "r-1",
    role_name_ko: "HR Operator",
    scope: { kind: "LEGAL_ENTITY", node_id: "org-1", node_name: "HQ Corp", include_descendants: true },
    valid_from: "2026-10-01T00:00:00Z",
    valid_to: "2027-04-01T00:00:00Z",
    effective_in_setup: false,
    enforcement: "ENFORCED",
    reason_code: "PROMOTION_OR_REASSIGNMENT",
    granted_by: "acc-ops",
    granted_at: "2026-10-01T01:00:00Z",
  },
];

const sampleEffective: AccessEffective = {
  account_id: "acc-1",
  is_ops: false,
  phase: "OPERATING",
  as_of: "2026-10-02T00:00:00Z",
  entries: [
    {
      domain: "hr_basic",
      level: "view",
      scope: { kind: "LEGAL_ENTITY", node_id: "org-1", node_name: "HQ Corp", include_descendants: true },
      grant_id: "g-1",
      role_id: "r-1",
      role_name_ko: "HR Operator",
      valid_from: "2026-10-01T00:00:00Z",
      valid_to: "2027-04-01T00:00:00Z",
      enforcement: "ENFORCED",
      caveats: ["scope_people"],
    },
    {
      domain: "hr_basic",
      level: "edit",
      scope: { kind: "LEGAL_ENTITY", node_id: "org-1", node_name: "HQ Corp", include_descendants: true },
      grant_id: "g-1",
      role_id: "r-1",
      role_name_ko: "HR Operator",
      valid_from: "2026-10-01T00:00:00Z",
      valid_to: "2027-04-01T00:00:00Z",
      enforcement: "ENFORCED",
      caveats: ["scope_people"],
    },
  ],
};

vi.mock("@tanstack/react-query", () => ({
  useQuery: (target: Parameters<typeof queryPath>[0]) => {
    const path = queryPath(target);
    if (path === "/api/v1/users/me") return { data: { id: "acc-1" }, isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
    if (path === "/api/v1/org-structure") {
      return {
        data: { entities: [{ id: "org-1", name: "HQ Corp", kind: "LEGAL_ENTITY", headcount: 25, children: [] }] },
        isPending: false,
        isSuccess: true,
        error: null,
        refetch: vi.fn(),
      };
    }
    if (path === "/api/v1/users") return { data: { items: sampleAccounts, total: 2 }, isPending: false, isSuccess: true, isFetching: false, error: null, refetch: vi.fn() };
    if (path === "/api/v1/access/roles") {
      return {
        data: { items: [{ id: "r-1", name_ko: "HR Operator", status: "ACTIVE", version: 1, holder_count: 1, lines: [{ domain: "hr_basic", levels: ["view", "edit"] }] }] },
        isPending: false,
        isSuccess: true,
        error: null,
        refetch: vi.fn(),
      };
    }
    if (path === "/api/v1/access/catalog") {
      return { data: { domains: [{ domain: "hr_basic", grantable: true, levels: ["view", "edit"], operations: [] }] }, isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
    }
    if (path === "/api/v1/access/grants") return { data: { items: sampleGrants }, isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
    if (path === "/api/v1/access/accounts/{accountId}/effective") return { data: sampleEffective, isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
    if (path === "/api/v1/policy/catalog") {
      return { data: [{ id: "p-1", stable_key: "pol.hr_baseline", title: "HR Baseline Policy", effect: "permit", status: "enforced", source: "seed", validation_status: "valid", updated_at: "2026-10-01T00:00:00Z" }], isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
    }
    if (path === "/api/v1/policy/drafts") {
      return { data: [{ id: "d-1", draft_key: "hr.self_read", title: "Self Read Draft", normalized_row: null, generated_policy_text: "", validation_status: "valid", validation_errors: [], review_status: "review_pending", reviewer_id: null, created_by: "acc-ops", created_at: "2026-10-01T00:00:00Z", updated_at: "2026-10-01T00:00:00Z" }], isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
    }
    return { data: undefined, isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
  },
}));

beforeAll(() => loadCatalog("ko"));

test("AccessCheckPage hides unboarded analyzer breakdown and draft overlay by default until access-analyzer toggle is enabled", () => {
  toggleState.analyzer = false;
  const offHtml = renderToStaticMarkup(<AccessCheckPage />);
  expect(offHtml).toContain('data-pattern="form"');
  expect(offHtml).toContain(t("accessCheck.pickAccount"));
  expect(offHtml).toContain("Kim Manager");
  expect(offHtml).toContain("HQ Corp");
  expect(offHtml).toContain("HR Operator");
  expect(offHtml).toContain(t("accessCheck.directToggle"));
  expect(offHtml).toContain(t("accessCheck.runSingle"));
  expect(offHtml).toContain(t("accessCheck.runBulk"));
  expect(offHtml).not.toContain(t("accessCheck.draftLive"));
  expect(offHtml).not.toContain(t("accessCheck.rbacTitle"));
  expect(offHtml).not.toContain("directAccount");

  toggleState.analyzer = true;
  const onHtml = renderToStaticMarkup(<AccessCheckPage />);
  expect(onHtml).toContain('data-pattern="form"');
  expect(onHtml).toContain(t("accessCheck.draftLive"));
  expect(onHtml).toContain(t("accessCheck.rbacTitle"));
  expect(onHtml).toContain(t("accessCodes.domain.hr_basic"));
  expect(onHtml).toContain(t("accessCodes.caveat.scope_people"));
  toggleState.analyzer = false;
});

test("AccessCheckBreakdown displays Cedar Allow/Deny verdict, resolved policy labels, matrix, and RBAC provenance", () => {
  const html = renderToStaticMarkup(
    <AccessCheckBreakdown
      accountId="acc-1"
      subjectLabel="Kim Manager · E-100"
      orgLabel="Entity · HQ Corp"
      pointResult={{
        outcome: { effect: "allow", determining_policies: ["pol.hr_baseline", "pol-1"], errors: [], reason: "matched" },
        action: "view",
        resourceType: "employee",
        resourceId: "emp-1",
        draftTitle: "Self Read Draft",
      }}
      bulkResults={[
        { action: "view", outcome: { effect: "allow", determining_policies: ["pol-1"], errors: [], reason: "matched" } },
        { action: "edit", outcome: { effect: "deny", determining_policies: [], errors: [], reason: "default" } },
      ]}
      policyCatalog={[{ id: "p-1", stable_key: "pol.hr_baseline", title: "HR Baseline Policy", effect: "permit", status: "enforced", source: "seed", validation_status: "valid", updated_at: "2026-10-01T00:00:00Z" }]}
      policyDrafts={[]}
      effective={{ data: sampleEffective, isPending: false, isSuccess: true, error: null, refetch: vi.fn() } as never}
      grants={sampleGrants}
      accounts={sampleAccounts}
      domainOrder={["hr_basic"]}
      roots={[{ id: "org-1", name: "HQ Corp", kind: "LEGAL_ENTITY", headcount: 25, children: [] }]}
      reasonCodes={[{ code: "PROMOTION_OR_REASSIGNMENT", label: "Role Assignment" }]}
    />,
  );
  expect(html).toContain(t("accessCheck.effect.allow"));
  expect(html).toContain(t("accessCheck.effect.deny"));
  expect(html).toContain("HR Baseline Policy (pol.hr_baseline)");
  expect(html).toContain("pol-1");
  expect(html).toContain(t("accessCheck.mode.draft", { title: "Self Read Draft" }));
  expect(html).toContain("Role Assignment");
  expect(html).toContain(t("accessCodes.caveat.scope_people"));
});
