// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import {
  buildDelegationRequest,
  type ApprovalDelegation,
  type ApprovalPolicy,
} from "../api";
import { ApprovalDelegationsView } from "./approval-delegations-panel";
import { ApprovalPoliciesEditor } from "./approval-policies-panel";

beforeAll(() => loadCatalog("en"));

const SAMPLE_POLICIES: ApprovalPolicy[] = [
  {
    id: "00000000-0000-0000-0000-000000000010",
    doc_class: "org_structure",
    version: 2,
    due_mode: "BUSINESS_DAYS",
    default_step_business_days: 3,
    allow_bulk: false,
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
        resolver_kind: "ROLE",
        role_key: "hr_director",
        user_id: null,
        business_days_override: 5,
        allow_acting_head: false,
        co_head_rule: "ALL",
      },
    ],
  },
  {
    id: null,
    doc_class: "payroll_run",
    version: 0,
    due_mode: "LEGAL_DEADLINE",
    default_step_business_days: 3,
    allow_bulk: false,
    allow_return: true,
    allow_delegation: true,
    active: true,
    configured: false,
    created_by: null,
    created_at: null,
    steps: [],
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
  {
    id: "00000000-0000-0000-0000-000000000202",
    delegator_user_id: "00000000-0000-0000-0000-000000000003",
    delegator_name: "Carol Lee",
    delegate_user_id: "00000000-0000-0000-0000-000000000004",
    delegate_name: "David Choi",
    doc_classes: ["leave", "general"],
    valid_from: "2026-11-01",
    valid_to: "2026-11-05",
    reason: "Business trip",
    revoked_at: "2026-11-02T09:00:00Z",
    revoked_by: "00000000-0000-0000-0000-000000000003",
    created_by: "00000000-0000-0000-0000-000000000003",
    created_at: "2026-10-30T09:00:00Z",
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

test("ApprovalPoliciesEditor renders policy version, default business days, flags, and route steps", () => {
  const html = renderWithQuery(<ApprovalPoliciesEditor items={SAMPLE_POLICIES} canManage />);
  expect(html).toContain(t("settingsHub.approvalPolicy.title"));
  expect(html).toContain(t("settingsHub.approvalPolicy.versionBadge", { version: 2 }));
  expect(html).toContain(t("settingsHub.approvalPolicy.allowBulk"));
  expect(html).toContain(t("settingsHub.approvalPolicy.allowReturn"));
  expect(html).toContain(t("settingsHub.approvalPolicy.allowDelegation"));
  expect(html).toContain("#1");
  expect(html).toContain("#2");
  expect(html).toContain("hr_director");
  expect(html).toContain(t("settingsHub.approvalPolicy.addStep"));
  expect(html).toContain(t("settingsHub.approvalPolicy.save"));
});

test("ApprovalPoliciesEditor hides save and add-step controls for read-only viewers", () => {
  const html = renderWithQuery(<ApprovalPoliciesEditor items={SAMPLE_POLICIES} canManage={false} />);
  expect(html).not.toContain(t("settingsHub.approvalPolicy.save"));
  expect(html).not.toContain(t("settingsHub.approvalPolicy.addStep"));
});

test("ApprovalDelegationsView renders max-days badge, active/revoked rows, and manager delegator field", () => {
  const managerHtml = renderWithQuery(
    <ApprovalDelegationsView items={SAMPLE_DELEGATIONS} canManage maxDays={30} />,
  );
  expect(managerHtml).toContain(t("settingsHub.delegation.title"));
  expect(managerHtml).toContain(t("settingsHub.delegation.maxDaysBadge", { days: 30 }));
  expect(managerHtml).toContain(t("settingsHub.delegation.delegatorLabel"));
  expect(managerHtml).toContain("Alice Kim");
  expect(managerHtml).toContain("Bob Park");
  expect(managerHtml).toContain("2026-12-10 ~ 2026-12-20");
  expect(managerHtml).toContain(t("settingsHub.delegation.statusActive"));
  expect(managerHtml).toContain(t("settingsHub.delegation.statusRevoked"));
  expect(managerHtml).toContain(t("settingsHub.delegation.revoke"));

  const memberHtml = renderWithQuery(
    <ApprovalDelegationsView items={SAMPLE_DELEGATIONS} canManage={false} maxDays={14} />,
  );
  expect(memberHtml).not.toContain(t("settingsHub.delegation.delegatorLabel"));
  expect(memberHtml).toContain(t("settingsHub.delegation.maxDaysBadge", { days: 14 }));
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

  expect(
    buildDelegationRequest({
      delegatorUserId: "00000000-0000-0000-0000-000000000001",
      delegateUserId: "00000000-0000-0000-0000-000000000002",
      scope: "leave",
      validFrom: "2026-12-10",
      validTo: "2026-12-15",
      noteText: "",
    }),
  ).toEqual({
    delegator_user_id: "00000000-0000-0000-0000-000000000001",
    delegate_user_id: "00000000-0000-0000-0000-000000000002",
    doc_classes: ["leave"],
    valid_from: "2026-12-10",
    valid_to: "2026-12-15",
  });
});
