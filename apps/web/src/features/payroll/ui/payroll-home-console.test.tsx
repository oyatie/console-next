// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { PayrollHomeConsole } from "./payroll-home-console";

const state = vi.hoisted(() => ({
  hasSensitive: true,
  runsCalls: [] as unknown[],
}));

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => vi.fn(),
  Link: ({ children, className }: { children: ReactNode; className?: string }) => <bdi className={className}>{children}</bdi>,
}));

vi.mock("@tanstack/react-query", async original => {
  const actual = await original<typeof import("@tanstack/react-query")>();
  return {
    ...actual,
    useQuery: (descriptor: unknown) => {
      const text = JSON.stringify(descriptor);
      if (text.includes("/api/v1/payroll/pay-groups")) {
        return {
          isPending: false,
          isSuccess: true,
          isError: false,
          error: null,
          refetch: () => {},
          data: {
            manageable_group_ids: ["group-1", "group-2"],
            legal_entities: [
              { id: "entity-1", name: "Alpha Corp" },
              { id: "entity-2", name: "Beta Corp" },
            ],
            items: [
              {
                id: "group-1",
                legal_entity_id: "entity-1",
                name: "Standard Monthly",
                pay_date_rule: { day: 25, month_offset: 0, non_business_day: "PREVIOUS" },
                base_period: { start_day: "FIRST", month_offset: 0 },
                variable_period: { start_day: 16, month_offset: -1 },
                proration: "CALENDAR_DAYS",
                channel: "ATTESTATION_ONLY",
                sensitive: false,
                pay_basis_allowed: ["MONTHLY"],
              },
              ...(state.hasSensitive
                ? [
                    {
                      id: "group-2",
                      legal_entity_id: "entity-2",
                      name: "Executive Monthly",
                      pay_date_rule: { day: "LAST_DAY", month_offset: 0, non_business_day: "PREVIOUS" },
                      base_period: { start_day: "FIRST", month_offset: 0 },
                      variable_period: { start_day: 16, month_offset: -1 },
                      proration: "CALENDAR_DAYS",
                      channel: "ATTESTATION_ONLY",
                      sensitive: true,
                      pay_basis_allowed: ["MONTHLY"],
                    },
                  ]
                : []),
            ],
          },
        };
      }
      if (text.includes("/api/v1/org-structure")) {
        return {
          isPending: false,
          isSuccess: true,
          isError: false,
          error: null,
          refetch: () => {},
          data: {
            tenant_name: "Demo Tenant",
            phase: "OPERATING",
            entities: [
              {
                kind: "LEGAL_ENTITY",
                id: "entity-1",
                name: "Alpha Corp",
                headcount: 10,
                direct_headcount: 0,
                dispatched_headcount: 0,
                chips: [],
                children: [
                  {
                    kind: "WORKPLACE",
                    id: "wp-1",
                    name: "Seoul HQ",
                    headcount: 10,
                    direct_headcount: 0,
                    dispatched_headcount: 0,
                    chips: [],
                    children: [],
                  },
                ],
              },
            ],
            unplaced: [],
          },
        };
      }
      return {
        isPending: false,
        isSuccess: true,
        isError: false,
        error: null,
        refetch: () => {},
        data: { phase: "OPERATING", is_ops: false, entries: [] },
      };
    },
    useInfiniteQuery: (descriptor: unknown) => {
      state.runsCalls.push(descriptor);
      return {
        isPending: false,
        isSuccess: true,
        isError: false,
        error: null,
        hasNextPage: false,
        isFetchingNextPage: false,
        fetchNextPage: vi.fn(),
        refetch: () => {},
        data: { pages: [{ items: [], total: 0, limit: 50, offset: 0 }] },
      };
    },
  };
});

beforeAll(() => loadCatalog("en"));
beforeEach(() => {
  state.hasSensitive = true;
  state.runsCalls = [];
});

test("PayrollHomeConsole renders entity, workplace, month, and sensitive filters when pay groups exist", () => {
  const html = renderToStaticMarkup(<PayrollHomeConsole setupAccess="signed-in" createAccess="signed-in" />);
  expect(html).toContain(t("payroll.entity"));
  expect(html).toContain(t("payroll.home.filter.workplace"));
  expect(html).toContain(t("payroll.create.month"));
  expect(html).toContain(t("payroll.home.filter.sensitiveOnly"));
  expect(html).toContain("Standard Monthly");
  expect(html).toContain("Executive Monthly");
  expect(JSON.stringify(state.runsCalls[0])).toContain('"pay_group_id":"group-1"');
  expect(JSON.stringify(state.runsCalls[0])).toContain('"legal_entity_id":"entity-1"');
});

test("PayrollHomeConsole omits the sensitive toggle when no sensitive pay group is visible", () => {
  state.hasSensitive = false;
  const html = renderToStaticMarkup(<PayrollHomeConsole setupAccess="signed-in" createAccess="signed-in" />);
  expect(html).not.toContain(t("payroll.home.filter.sensitiveOnly"));
  expect(html).toContain(t("payroll.home.filter.workplace"));
});
