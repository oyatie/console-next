// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { OrgTabs } from "./org-tabs";

const state = vi.hoisted(() => ({ tab: undefined as string | undefined, level: "edit" }));
vi.mock("@tanstack/react-router", () => ({
  createLazyRoute: () => () => ({}),
  lazyRouteComponent: () => null,
  getRouteApi: () => ({ useSearch: () => ({ tab: state.tab }), useNavigate: () => vi.fn() }),
  useNavigate: () => vi.fn(),
  useSearch: () => ({ tab: state.tab }),
  useRouter: () => ({ buildLocation: ({ search }: { search: { tab?: string } }) => ({ href: `/org?tab=${search.tab}` }) }),
  useRouterState: () => state.tab,
  Link: ({ to, search, children }: { to: string; search?: object; children: ReactNode }) => <span data-to={to} data-search={JSON.stringify(search)}>{children}</span>,
}));
vi.mock("@tanstack/react-query", async original => ({
  ...await original<object>(),
  useQuery: () => ({ data: { is_ops: false, entries: ["view", state.level].map(level => ({ grant_id: level, role_name_ko: "held", domain: "org", level, enforcement: "ENFORCED", scope: { kind: "TENANT" } })) } }),
}));
vi.mock("../features/structure/ui/department-chart", () => ({ DepartmentChart: () => null }));
vi.mock("../reference/authz/ui/access-gate", () => ({ AccessGate: () => null }));
beforeAll(() => loadCatalog("ko"));

const head = () => renderToStaticMarkup(<OrgTabs />).split("</header>")[0]!;
const start = `data-to="/org" data-search="{}"`;

test("the change list starts a change from the chart, for whoever may edit the organization", () => {
  state.tab = "changes";
  expect(head()).toContain(t("orgChange.subject"));
  expect(head()).toContain(start);
  state.level = "view";
  expect(head()).not.toContain(t("orgChange.subject"));
  state.level = "edit";
  state.tab = undefined;
  expect(head()).not.toContain(t("orgChange.subject"));
});

test("the views stand in the title's line, with no empty panel under them", () => {
  state.tab = "changes";
  expect(head()).toContain('aria-current="page"');
  expect(head()).not.toContain("data-page-view");
});
