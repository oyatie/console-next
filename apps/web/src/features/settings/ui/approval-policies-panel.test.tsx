// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import {
  buildDelegationRequest,
  type ApprovalDelegation,
  type ApprovalPolicy,
} from "../api";
import {
  ApprovalDelegationsPanel,
  ApprovalDelegationsView,
} from "./approval-delegations-panel";
import {
  ApprovalPoliciesEditor,
  ApprovalPoliciesPanel,
} from "./approval-policies-panel";

const toggleState = vi.hoisted(() => ({ enabled: false }));
vi.mock("../../../lib/release-toggles", () => ({
  useReleaseToggle: (name: string) => name === "approval-policies-ui" && toggleState.enabled,
}));

beforeAll(() => loadCatalog("en"));
beforeEach(() => {
  toggleState.enabled = false;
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
        role_key: "org_change_approve",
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
  expect(html).toContain(t("settingsHub.approvalPolicy.allowDelegation"));
  expect(html).not.toContain("Allow bulk approval");
  expect(html).toContain("#1");
  expect(html).toContain("#2");
  expect(html).toContain("org_change_approve");
});

test("ApprovalDelegationsView renders active delegations and revoke button", () => {
  const html = renderWithQuery(<ApprovalDelegationsView items={SAMPLE_DELEGATIONS} canManage maxDays={30} />);
  expect(html).toContain(t("settingsHub.delegation.title"));
  expect(html).toContain("Alice Kim");
  expect(html).toContain("Bob Park");
  expect(html).toContain(t("settingsHub.delegation.revoke"));
});

test("buildDelegationRequest maps scope and trims optional fields", () => {
  expect(
    buildDelegationRequest({
      delegatorUserId: "  ",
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
