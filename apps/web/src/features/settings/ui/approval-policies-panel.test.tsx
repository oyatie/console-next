// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { i18n, loadCatalog, t } from "@console/i18n";
import {
  ApiError,
  buildDelegationRequest,
  type ApprovalDelegation,
  type ApprovalPolicy,
} from "../api";
import { delegationStatus, grantKeys, MAX_POLICY_STEPS } from "../domain/approval-rules";
import { accessCatalogQuery } from "../api";
import {
  ApprovalDelegationsPanel,
  ApprovalDelegationsView,
} from "./approval-delegations-panel";
import {
  ApprovalPoliciesEditor,
  ApprovalPoliciesPanel,
} from "./approval-policies-panel";
import { policyDraft, policySaveBody } from "../domain/approval-policy-draft";

const toggleState = vi.hoisted(() => ({ enabled: false }));
vi.mock("../../../lib/release-toggles", () => ({
  useReleaseToggle: (name: string) => name === "approval-policies-ui" && toggleState.enabled,
}));

// A save's refusal, set by a test; the command is otherwise the real one.
const saveRefusal = vi.hoisted(() => ({ error: null as unknown }));
vi.mock("../../../lib/react/command", async (original) => {
  const actual = await original<typeof import("../../../lib/react/command")>();
  return {
    ...actual,
    useCommand: ((opts: Parameters<typeof actual.useCommand>[0]) => {
      const real = actual.useCommand(opts);
      return saveRefusal.error ? { ...real, error: saveRefusal.error } : real;
    }) as typeof actual.useCommand,
  };
});

beforeAll(() => loadCatalog("en"));
beforeEach(() => {
  toggleState.enabled = false;
  saveRefusal.error = null;
});

const SAMPLE_POLICIES: ApprovalPolicy[] = [
  {
    id: "00000000-0000-0000-0000-000000000010",
    doc_class: "org_structure",
    version: 2,
    due_mode: "BUSINESS_DAYS",
    default_step_business_days: 3,
    allow_return: true,
    allow_delegation: true,
    active: true,
    configured: true,
    created_by: "00000000-0000-0000-0000-000000000099",
    created_at: "2026-12-09T00:00:00Z",
    steps: [
      {
        id: "00000000-0000-0000-0000-000000000101",
        step_order: 1,
        step_kind: "APPROVE",
        resolver_kind: "ORG_UNIT_HEAD",
        role_key: null,
        user_id: null,
        business_days_override: null,
        allow_acting_head: true,
        co_head_rule: "ANY",
      },
      {
        id: "00000000-0000-0000-0000-000000000102",
        step_order: 2,
        step_kind: "AGREE",
        resolver_kind: "GRANT_HOLDER",
        role_key: "org::approve",
        user_id: null,
        business_days_override: 5,
        allow_acting_head: false,
        co_head_rule: "ALL",
      },
    ],
  },
];

const SAMPLE_DELEGATIONS: ApprovalDelegation[] = [
  {
    id: "00000000-0000-0000-0000-000000000201",
    delegator_user_id: "00000000-0000-0000-0000-000000000001",
    delegator_name: "Alice Kim",
    delegate_user_id: "00000000-0000-0000-0000-000000000002",
    delegate_name: "Bob Park",
    doc_classes: null,
    valid_from: "2026-12-10",
    valid_to: "2026-12-20",
    reason: "Annual leave coverage",
    revoked_at: null,
    revoked_by: null,
    created_by: "00000000-0000-0000-0000-000000000001",
    created_at: "2026-12-09T01:00:00Z",
  },
];

const CATALOG = {
  domains: [
    { domain: "org", grantable: true, levels: ["view", "approve"], operations: [] },
    { domain: "discipline", grantable: false, levels: ["view"], operations: [] },
  ],
  levels: [], scope_kinds: [], reason_domain: "role_change",
};

function renderWithQuery(node: React.ReactElement): string {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  try {
    return renderToStaticMarkup(<QueryClientProvider client={client}>{node}</QueryClientProvider>);
  } finally {
    client.clear();
  }
}

test("approval policy and delegation panels render nothing when approval-policies-ui toggle is off", () => {
  expect(renderWithQuery(<ApprovalPoliciesPanel />)).toBe("");
  expect(renderWithQuery(<ApprovalDelegationsPanel />)).toBe("");
});

test("ApprovalPoliciesEditor renders version, return/delegation flags without allowBulk, and GRANT_HOLDER steps", () => {
  const html = renderWithQuery(<ApprovalPoliciesEditor items={SAMPLE_POLICIES} canManage />);
  expect(html).toContain(t("settingsHub.approvalPolicy.title"));
  expect(html).toContain(t("settingsHub.approvalPolicy.versionBadge", { version: 2 }));
  expect(html).toContain(t("settingsHub.approvalPolicy.allowReturn"));
  // The on/off controls are the two policy flags and each step's acting-head rule; no bulk-approval flag.
  const toggles = [...html.matchAll(/<button[^>]*aria-pressed="(true|false)"[^>]*>(.*?)<\/button>/g)].map(m => `${m[2]}=${m[1]}`);
  expect(toggles).toEqual([
    `${t("settingsHub.approvalPolicy.allowReturn")}=true`,
    `${t("settingsHub.approvalPolicy.allowDelegation")}=true`,
    `${t("settingsHub.approvalPolicy.actingHead")}=true`,
    `${t("settingsHub.approvalPolicy.actingHead")}=false`,
  ]);
  expect(html).toContain("#1");
  expect(html).toContain("#2");
  expect(html).toContain(t("settingsHub.approvalPolicy.grantKeyHelp"));
  expect(html).not.toContain(t("settingsHub.approvalPolicy.stepsCap", { max: MAX_POLICY_STEPS }));
});

test("a permission-holder step offers the Access catalog's grantable permissions, not free text", async () => {
  expect(grantKeys(CATALOG as never).map((g) => g.key)).toEqual(["org::view", "org::approve"]);
  // A step waits for nobody when no role can be given its permission: the server's list decides.
  const enforced = { domains: CATALOG.domains.map((d) => ({ ...d, enforced: d.domain === "org" ? [{ level: "approve", scope_kinds: ["TENANT"] }] : [] })) };
  expect(grantKeys(enforced as never).map((g) => g.key)).toEqual(["org::approve"]);
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  await client.fetchQuery({ ...accessCatalogQuery, queryFn: async () => CATALOG as never });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><ApprovalPoliciesEditor items={SAMPLE_POLICIES} canManage /></QueryClientProvider>);
  client.clear();
  // The saved key is a choice of the select (its options open only in a browser), never a typed value.
  expect(html).toContain('data-form-value="org::approve"');
  expect(html).not.toContain('placeholder="org::approve"');
  expect(html).not.toContain(t("settingsHub.approvalPolicy.grantKeysFailed"));
});

test("a step kind or rule this client does not know stays as the server gave it", () => {
  const step = { ...SAMPLE_POLICIES[0]!.steps[0]!, step_kind: "COUNTERSIGN", co_head_rule: "MAJORITY" };
  const html = renderWithQuery(<ApprovalPoliciesEditor items={[{ ...SAMPLE_POLICIES[0]!, steps: [step] }]} canManage />);
  expect(html).toContain('data-form-value="COUNTERSIGN"');
  expect(html).toContain('data-form-value="MAJORITY"');
});

test("a viewer who cannot manage policies reads each value as text, with no select to pick from", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { enabled: false } } });
  await client.fetchQuery({ ...accessCatalogQuery, queryFn: async () => CATALOG as never });
  const html = renderToStaticMarkup(<QueryClientProvider client={client}><ApprovalPoliciesEditor items={SAMPLE_POLICIES} canManage={false} /></QueryClientProvider>);
  client.clear();
  for (const value of ["BUSINESS_DAYS", "APPROVE", "AGREE", "ORG_UNIT_HEAD", "GRANT_HOLDER", "org::approve", "ANY", "ALL"]) {
    expect(html).not.toContain(`data-form-value="${value}"`);
  }
  for (const text of [
    t("settingsHub.approvalPolicy.dueMode.BUSINESS_DAYS"), t("settingsHub.approvalPolicy.stepKind.APPROVE"), t("settingsHub.approvalPolicy.stepKind.AGREE"),
    t("settingsHub.approvalPolicy.resolver.ORG_UNIT_HEAD"), t("settingsHub.approvalPolicy.resolver.GRANT_HOLDER"), t("settingsHub.approvalPolicy.coHead.ALL"),
  ]) expect(html).toContain(text);
  expect(html).toContain(t("settingsHub.approvalPolicy.dueModeLabel"));
});

test("a permission refusal asks for a pick from the list, never a typed key", async () => {
  await loadCatalog("ko");
  for (const locale of ["en", "ko"] as const) {
    i18n.set(locale);
    for (const code of ["approval_policy_grant_required", "approval_policy_grant_unknown"] as const) {
      const text = t(`settingsHub.error.${code}`);
      expect(text).not.toContain("::");
      if (locale === "en") expect(text).toMatch(/\bPick\b/);
    }
  }
  i18n.set("en");
});

test("Add step stops at the server's route limit and says so", () => {
  const steps = Array.from({ length: MAX_POLICY_STEPS }, (_, i) => ({ ...SAMPLE_POLICIES[0]!.steps[0]!, id: `step-${i}`, step_order: i + 1 }));
  const html = renderWithQuery(<ApprovalPoliciesEditor items={[{ ...SAMPLE_POLICIES[0]!, steps }]} canManage />);
  expect(MAX_POLICY_STEPS).toBe(20);
  expect(html).toContain(t("settingsHub.approvalPolicy.stepsCap", { max: MAX_POLICY_STEPS }));
  expect(html).toMatch(new RegExp(`<button[^>]*disabled=""[^>]*>${t("settingsHub.approvalPolicy.addStep")}</button>`));
});

test("ApprovalDelegationsView registers only the caller's own delegation and limits the reason", () => {
  const html = renderWithQuery(<ApprovalDelegationsView items={SAMPLE_DELEGATIONS} maxDays={30} today="2026-12-15" />);
  expect(html).toContain(t("settingsHub.delegation.title"));
  expect(html).toContain("Alice Kim");
  expect(html).toContain("Bob Park");
  expect(html).toContain(t("settingsHub.delegation.delegateLabel"));
  // No field names another delegator, and no raw user id is asked for.
  expect(html.match(/role="combobox"/g)).toHaveLength(1);
  expect(html).not.toContain("UUID");
  expect(html).toContain('maxLength="500"');
});

test("each delegation shows where it stands today and only a scheduled or active one can be revoked", () => {
  const at = (patch: Partial<ApprovalDelegation>, id: string) => ({ ...SAMPLE_DELEGATIONS[0]!, ...patch, id, delegate_name: id });
  const rows = [
    at({ valid_from: "2026-12-16", valid_to: "2026-12-20" }, "Scheduled one"),
    at({ valid_from: "2026-12-15", valid_to: "2026-12-15" }, "Active one"),
    at({ valid_from: "2026-12-01", valid_to: "2026-12-14" }, "Ended one"),
    at({ valid_from: "2026-12-10", valid_to: "2026-12-20", revoked_at: "2026-12-11T01:00:00Z", revoked_by: "00000000-0000-0000-0000-000000000001" }, "Revoked one"),
  ];
  expect(rows.map(row => delegationStatus(row, "2026-12-15"))).toEqual(["scheduled", "active", "ended", "revoked"]);
  const html = renderWithQuery(<ApprovalDelegationsView items={rows} maxDays={30} today="2026-12-15" />);
  const cells = [...html.matchAll(/<tr[^>]*data-id="([^"]+)"[^>]*>(.*?)<\/tr>/g)].map(([, , row]) => ({
    status: (["scheduled", "active", "ended", "revoked"] as const).find(status => row!.includes(`>${t(`settingsHub.delegation.status.${status}`)}<`)),
    revoke: row!.includes(`>${t("settingsHub.delegation.revoke")}<`),
  }));
  expect(cells).toEqual([
    { status: "scheduled", revoke: true },
    { status: "active", revoke: true },
    { status: "ended", revoke: false },
    { status: "revoked", revoke: false },
  ]);
});

test("buildDelegationRequest maps scope and trims optional fields", () => {
  expect(
    buildDelegationRequest({
      delegateUserId: " 00000000-0000-0000-0000-000000000002 ",
      scope: "all",
      validFrom: "2026-12-10",
      validTo: "2026-12-15",
      noteText: "  Coverage  ",
    }),
  ).toEqual({
    delegate_user_id: "00000000-0000-0000-0000-000000000002",
    doc_classes: null,
    valid_from: "2026-12-10",
    valid_to: "2026-12-15",
    reason: "Coverage",
  });
});

test("a save names the policy version its draft was opened from", () => {
  const opened = policyDraft(SAMPLE_POLICIES[0]!);
  expect(policySaveBody(opened).expected_version).toBe(2);
  expect(policySaveBody(policyDraft(undefined)).expected_version).toBe(0);
});

test("a save refused because another editor saved first offers to load the latest policy", () => {
  expect(renderWithQuery(<ApprovalPoliciesEditor items={SAMPLE_POLICIES} canManage />)).not.toContain(t("settingsHub.approvalPolicy.reload"));
  saveRefusal.error = new ApiError(409, "stale_revision", "the approval policy changed after it was opened");
  expect(renderWithQuery(<ApprovalPoliciesEditor items={SAMPLE_POLICIES} canManage />)).toContain(t("settingsHub.approvalPolicy.reload"));
});
