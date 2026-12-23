// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { queryPath } from "../../../lib/query";
import { PolicyDraftPage } from "./policy-draft-page";

vi.mock("@tanstack/react-router", () => ({
  getRouteApi: () => ({ useParams: () => ({ draftId: "draft-1" }) }),
  Link: ({ children, to }: { children: ReactNode; to: string }) => <span data-to={to}>{children}</span>,
}));
vi.mock("../../../reference/authz/ui/access-gate", async (original) => ({
  ...(await original<typeof import("../../../reference/authz/ui/access-gate")>()),
  AccessGate: ({ children }: { children: ReactNode }) => <>{children}</>,
}));
vi.mock("../../../lib/react/command", () => ({
  useCommand: () => ({ mutate: vi.fn(), isPending: false, error: null }),
}));
vi.mock("@tanstack/react-query", () => ({
  useQuery: (target: Parameters<typeof queryPath>[0]) => {
    const path = queryPath(target);
    if (path === "/api/v1/users/me") {
      return { data: { id: "acc-1" }, isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
    }
    if (path === "/api/v1/org-structure") {
      return {
        data: { entities: [{ id: "org-1", name: "HQ Corp", kind: "LEGAL_ENTITY", headcount: 10, children: [] }] },
        isPending: false,
        isSuccess: true,
        error: null,
        refetch: vi.fn(),
      };
    }
    if (path === "/api/v1/policy/drafts/{draft_id}") {
      return {
        data: {
          id: "draft-1",
          draft_key: "hr.bad_rule",
          title: "Broken HR rule",
          normalized_row: { effect: "permit", action: "view", resource_type: "employee",
            conditions: [{ attr: "cost_center", op: "ne", value: { kind: "subject_attr", value: "org" } }] },
          generated_policy_text: 'permit(principal, action == Action::"view", resource);',
          validation_status: "invalid",
          validation_errors: ["Unknown action foo", "Missing resource scope predicate"],
          review_status: "draft",
          reviewer_id: null,
          created_by: "acc-1",
          created_at: "2026-10-01T00:00:00Z",
          updated_at: "2026-10-01T00:00:00Z",
        },
        isPending: false,
        isSuccess: true,
        error: null,
        refetch: vi.fn(),
      };
    }
    return { data: undefined, isPending: false, isSuccess: true, error: null, refetch: vi.fn() };
  },
}));

beforeAll(() => loadCatalog("en"));

test("PolicyDraftPage wraps validation errors list inside div[role=alert] to preserve ul/li semantics", () => {
  const html = renderToStaticMarkup(<PolicyDraftPage />);
  expect(html).toContain(t("accessPolicies.draft.validationErrors"));
  expect(html).toContain('<div role="alert"><ul><li>Unknown action foo</li><li>Missing resource scope predicate</li></ul></div>');
  expect(html).not.toContain('<ul role="alert">');
});

test("a rule reads in words: its effect, and a condition this screen cannot edit", () => {
  const html = renderToStaticMarkup(<PolicyDraftPage />);
  for (const word of ["accessCheck.effect.allow", "accessCheck.effect.deny"] as const) expect(html).toContain(t(word));
  expect(html).not.toMatch(/>(permit|forbid)</);
  expect(html).toContain(`<code>cost_center</code> ${t("accessPolicies.condition.except")} <code>principal.org</code>`);
});
