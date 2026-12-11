// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import { queryPath } from "../../../lib/query";
import type { AccessEffective, AccessGrant, Account } from "../api";
import { AccessCheckBreakdown, type PointVerdict } from "./access-check-breakdown";
import { AccessCheckPage } from "./access-check-page";

const harness = vi.hoisted(() => ({
  analyzer: false,
  queriedPaths: [] as string[],
  authorizePointCalls: [] as unknown[],
  lastSubjectProps: null as Record<string, unknown> | null,
  lastBreakdownProps: null as Record<string, unknown> | null,
  capturedCommands: [] as { run: () => Promise<unknown> }[],
}));

vi.mock("../../../lib/release-toggles", () => ({
  released: (name: string) => name === "access-analyzer" && harness.analyzer,
  useReleaseToggle: (name: string) => name === "access-analyzer" && harness.analyzer,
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
vi.mock("../api/policy", async (original) => ({
  ...(await original<typeof import("../api/policy")>()),
  authorizePolicyPoint: vi.fn(async (body: unknown) => {
    harness.authorizePointCalls.push(body);
    return { outcome: { effect: "allow" as const, determining_policies: ["pol.hr_baseline"], errors: [], reason: "matched" } };
  }),
}));
vi.mock("../../../lib/react/command", () => ({
  useCommand: (cfg: { run: () => Promise<unknown> }) => {
    harness.capturedCommands.push(cfg);
    return { mutate: vi.fn(), isPending: false, error: null };
  },
}));
vi.mock("./access-check-subject", async (original) => {
  const actual = await original<typeof import("./access-check-subject")>();
  return {
    ...actual,
    AccessCheckSubject: (props: Parameters<typeof actual.AccessCheckSubject>[0]) => {
      harness.lastSubjectProps = props as unknown as Record<string, unknown>;
      return actual.AccessCheckSubject(props);
    },
  };
});
vi.mock("./access-check-breakdown", async (original) => {
  const actual = await original<typeof import("./access-check-breakdown")>();
  return {
    ...actual,
    AccessCheckBreakdown: (props: Parameters<typeof actual.AccessCheckBreakdown>[0]) => {
      harness.lastBreakdownProps = props as unknown as Record<string, unknown>;
      return actual.AccessCheckBreakdown(props);
    },
  };
});

const TENANT_ORG_ID = "00000000-0000-4000-8000-000000000099";
const sampleAccounts = [
  { id: "acc-1", display_name: "Kim Manager", employee_number: "E-100", employee_org_unit: "HR Team", has_passkey: true, is_active: true },
  { id: "acc-2", display_name: "Park Analyst", employee_number: "E-200", employee_org_unit: "Finance", has_passkey: true, is_active: true },
] as unknown as Account[];

const sampleGrants: AccessGrant[] = [
  {
    id: "g-1", account_id: "acc-1", account_display_name: "Kim Manager", account_active: true, account_has_passkey: true,
    role_id: "r-1", role_name_ko: "HR Operator",
    scope: { kind: "LEGAL_ENTITY", node_id: "org-1", node_name: "HQ Corp", include_descendants: true },
    valid_from: "2026-10-01T00:00:00Z", valid_to: "2027-04-01T00:00:00Z", effective_in_setup: false,
    enforcement: "ENFORCED", reason_code: "PROMOTION_OR_REASSIGNMENT", granted_by: "acc-2", granted_at: "2026-10-01T01:00:00Z",
  },
];

const sampleEffective: AccessEffective = {
  account_id: "acc-1", is_ops: false, phase: "OPERATING", as_of: "2026-10-02T00:00:00Z",
  entries: [
    {
      domain: "hr_basic", level: "view",
      scope: { kind: "LEGAL_ENTITY", node_id: "org-1", node_name: "HQ Corp", include_descendants: true },
      grant_id: "g-1", role_id: "r-1", role_name_ko: "HR Operator",
      valid_from: "2026-10-01T00:00:00Z", valid_to: "2027-04-01T00:00:00Z", enforcement: "ENFORCED", caveats: ["scope_people"],
    },
  ],
};

vi.mock("@tanstack/react-query", () => ({
  useQuery: (target: Parameters<typeof queryPath>[0]) => {
    const path = queryPath(target);
    harness.queriedPaths.push(path);
    if (path === "/api/v1/users/me") {
      return { data: { id: "acc-1", tenant: { name: "Hanbit Corp", phase: "OPERATING", go_live_at: null } }, isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
    }
    if (path === "/api/v1/me/authz") {
      return { data: { org_id: TENANT_ORG_ID, user_id: "acc-1", capabilities: [] }, isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
    }
    if (path === "/api/v1/org-structure") {
      return {
        data: { entities: [{ id: "le-1", name: "HQ Corp", kind: "LEGAL_ENTITY", headcount: 25, children: [{ id: "dept-1", name: "HR Team", kind: "DEPARTMENT", headcount: 5, children: [] }] }] },
        isPending: false, isSuccess: true, error: null, refetch: vi.fn(),
      };
    }
    if (path === "/api/v1/users") return { data: { items: sampleAccounts, total: 2 }, isPending: false, isSuccess: true, isFetching: false, error: null, refetch: vi.fn() };
    if (path === "/api/v1/access/roles") {
      return { data: { items: [{ id: "r-1", name_ko: "HR Operator", status: "ACTIVE", version: 1, holder_count: 1, lines: [{ domain: "hr_basic", levels: ["view"] }] }] }, isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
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
      return { data: [{ id: "00000000-0000-4000-8000-000000000710", draft_key: "hr.self_read", title: "Self Read Draft", normalized_row: null, generated_policy_text: "", validation_status: "valid", validation_errors: [], review_status: "review_pending", reviewer_id: null, created_by: "acc-2", created_at: "2026-10-01T00:00:00Z", updated_at: "2026-10-01T00:00:00Z" }], isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
    }
    return { data: undefined, isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
  },
}));

beforeAll(async () => {
  await loadCatalog("en");
  await loadCatalog("ko");
});

beforeEach(() => {
  harness.analyzer = false;
  harness.queriedPaths = [];
  harness.authorizePointCalls = [];
  harness.lastSubjectProps = null;
  harness.lastBreakdownProps = null;
  harness.capturedCommands = [];
  i18n.set("ko");
});

test("when access-analyzer toggle is off, /access/check renders only the base form without analyzer UI or grants queries", () => {
  const koOff = renderToStaticMarkup(<AccessCheckPage />);
  expect(koOff).toContain('data-pattern="form"');
  expect(koOff).toContain(t("accessCheck.title"));
  expect(koOff).not.toContain(t("accessCheck.analyzerTitle"));
  expect(koOff).toContain(t("accessCheck.base.subjectLabel"));
  expect(koOff).toContain(t("accessCheck.base.orgLabel"));
  expect(koOff).toContain(t("accessCheck.base.rolesLabel"));
  expect(koOff).toContain(t("accessCheck.action.view"));
  expect(koOff).toContain(TENANT_ORG_ID);
  expect(koOff).not.toContain(t("accessCheck.pickAccount"));
  expect(koOff).not.toContain(t("accessCheck.directToggle"));
  expect(koOff).not.toContain(t("accessCheck.draftLive"));
  expect(koOff).not.toContain(t("accessCheck.rbacTitle"));
  expect(harness.queriedPaths).not.toContain("/api/v1/access/grants");
  expect(harness.queriedPaths).not.toContain("/api/v1/users");
  expect(harness.queriedPaths).not.toContain("/api/v1/access/roles");
  expect(harness.queriedPaths).not.toContain("/api/v1/policy/catalog");
  expect(harness.queriedPaths).not.toContain("/api/v1/policy/drafts");

  i18n.set("en");
  const enOff = renderToStaticMarkup(<AccessCheckPage />);
  expect(enOff).toContain("Access check");
  expect(enOff).toContain(t("accessCheck.action.view"));
  expect(enOff).not.toContain("Access analyzer");
});

test("when access-analyzer toggle is on, /access/check renders analyzer with caller tenant OrgId (never department nodes)", async () => {
  harness.analyzer = true;
  i18n.set("en");
  const html = renderToStaticMarkup(<AccessCheckPage />);
  expect(html).toContain("Access analyzer");
  expect(html).toContain(t("accessCheck.draftLive"));
  expect(html).toContain(t("accessCheck.rbacTitle"));
  expect(html).toContain(`Hanbit Corp (${TENANT_ORG_ID})`);
  expect(html).toContain("Tenant organization");
  expect(html).not.toContain("Organization scope");
  expect(html).not.toContain("dept-1");

  // Running a point check sends the real tenant OrgId, never a legal entity or department node id.
  await harness.capturedCommands[0]!.run();
  expect(harness.authorizePointCalls[0]).toMatchObject({ org: TENANT_ORG_ID, user_id: "acc-1" });
});

test("AccessCheckBreakdown renders snapshotted verdict subject/org/roles rather than live props", () => {
  const verdict: PointVerdict = {
    outcome: { effect: "allow", determining_policies: ["pol.hr_baseline", "draft:00000000-0000-4000-8000-000000000710"], errors: [], reason: "matched" },
    action: "view",
    resourceType: "employee",
    resourceId: "emp-1",
    subjectLabel: "Kim Manager · E-100",
    orgLabel: `Hanbit Corp (${TENANT_ORG_ID})`,
    roles: ["HR Operator"],
    draftTitle: "Self Read Draft",
  };
  const html = renderToStaticMarkup(
    <AccessCheckBreakdown
      accountId="acc-2"
      pointResult={verdict}
      bulkResults={[]}
      policyCatalog={[{ id: "p-1", stable_key: "pol.hr_baseline", title: "HR Baseline Policy", effect: "permit", status: "enforced", source: "seed", validation_status: "valid", updated_at: "2026-10-01T00:00:00Z" }]}
      policyDrafts={[{ id: "00000000-0000-4000-8000-000000000710", draft_key: "hr.self_read", title: "Self Read Draft", normalized_row: null, generated_policy_text: "", validation_status: "valid", validation_errors: [], review_status: "review_pending", reviewer_id: null, created_by: "acc-2", created_at: "2026-10-01T00:00:00Z", updated_at: "2026-10-01T00:00:00Z" }]}
      effective={{ data: sampleEffective, isPending: false, isSuccess: true, error: null, refetch: vi.fn() } as never}
      grants={sampleGrants}
      accounts={sampleAccounts}
      domainOrder={["hr_basic"]}
      roots={[{ id: "le-1", name: "HQ Corp", kind: "LEGAL_ENTITY", headcount: 25, children: [] }]}
      reasonCodes={[{ code: "PROMOTION_OR_REASSIGNMENT", label: "Role Assignment" }]}
    />,
  );
  const verdictCard = html.split("</section>")[0]!;
  expect(verdictCard).toContain("Kim Manager · E-100");
  expect(verdictCard).toContain("HR Operator");
  expect(verdictCard).toContain("HR Baseline Policy (pol.hr_baseline)");
  expect(verdictCard).toContain("Self Read Draft (draft:00000000-0000-4000-8000-000000000710)");
  expect(verdictCard).not.toContain("Park Analyst");
});

test("changing account, direct IDs, or roles clears prior Allow/Deny verdicts so unevaluated subjects never inherit stale results", async () => {
  vi.resetModules();
  const stateValues: unknown[] = [];
  let cursor = 0;
  vi.doMock("react", async (original) => {
    const actual = await original<typeof import("react")>();
    return {
      ...actual,
      useState: <T,>(initial: T | (() => T)) => {
        const idx = cursor++;
        if (!(idx in stateValues)) {
          stateValues[idx] = typeof initial === "function" ? (initial as () => T)() : initial;
        }
        const setState = (next: T | ((prev: T) => T)) => {
          stateValues[idx] = typeof next === "function" ? (next as (prev: T) => T)(stateValues[idx] as T) : next;
        };
        return [stateValues[idx] as T, setState] as const;
      },
    };
  });
  harness.analyzer = true;
  const { AccessCheckPage: Page } = await import("./access-check-page");
  const renderOnce = () => {
    cursor = 0;
    harness.capturedCommands = [];
    return renderToStaticMarkup(<Page />);
  };

  renderOnce();
  await harness.capturedCommands[0]!.run();
  const withVerdict = renderOnce();
  expect(withVerdict).toContain(t("accessCheck.effect.allow"));
  expect(harness.lastBreakdownProps?.pointResult).not.toBeNull();

  // Picking another account must immediately clear the verdict.
  (harness.lastSubjectProps!.onPickAccount as (a: Account) => void)(sampleAccounts[1]!);
  const afterPick = renderOnce();
  expect(harness.lastBreakdownProps?.pointResult).toBeNull();
  expect(afterPick).not.toContain(t("accessCheck.effect.allow"));

  // Re-evaluate, then mutate direct org ID and roles: both must clear the verdict.
  await harness.capturedCommands[0]!.run();
  renderOnce();
  expect(harness.lastBreakdownProps?.pointResult).not.toBeNull();
  (harness.lastSubjectProps!.onDirectOrgId as (v: string) => void)("00000000-0000-4000-8000-000000000077");
  renderOnce();
  expect(harness.lastBreakdownProps?.pointResult).toBeNull();

  await harness.capturedCommands[0]!.run();
  renderOnce();
  expect(harness.lastBreakdownProps?.pointResult).not.toBeNull();
  (harness.lastSubjectProps!.onClearRoles as () => void)();
  renderOnce();
  expect(harness.lastBreakdownProps?.pointResult).toBeNull();

  vi.doUnmock("react");
});
