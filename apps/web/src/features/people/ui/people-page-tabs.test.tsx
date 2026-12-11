// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { PeoplePageTabs } from "./people-page-tabs";

const state = vi.hoisted(() => ({
  access: { is_ops: true, entries: [] } as { is_ops: boolean; entries: unknown[] },
  navigate: vi.fn(),
}));

vi.mock("@tanstack/react-query", () => ({
  useQuery: () => ({ data: state.access, isPending: false, error: null }),
}));

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => state.navigate,
  useRouteContext: () => ({ peopleAccess: { team: { domain: "hr_basic", level: "view" } } }),
  useRouter: () => ({
    buildLocation: ({ to, search }: { to?: string; search?: Record<string, unknown> | ((prev: Record<string, unknown>) => Record<string, unknown>) }) => {
      const resolved = typeof search === "function" ? search({}) : search;
      const params = new URLSearchParams();
      if (resolved && typeof resolved === "object") {
        for (const [key, value] of Object.entries(resolved)) {
          if (value !== undefined) params.set(key, String(value));
        }
      }
      const query = params.toString();
      return { href: `${to ?? "/people"}${query ? `?${query}` : ""}` };
    },
  }),
  useRouterState: () => undefined,
}));

beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  state.access = { is_ops: true, entries: [] };
  state.navigate.mockReset();
});

test("PeoplePageTabs includes roster, my team (when accessible), first-class appointments route, and exits", () => {
  const html = renderToStaticMarkup(<PeoplePageTabs current="roster" onRoute="/people" />);
  expect(html).toContain(t("roster.page.roster"));
  expect(html).toContain(t("team.title"));
  expect(html).toContain(t("roster.page.appointments"));
  expect(html).toContain(t("roster.page.exits"));
  expect(html).toContain('href="/team"');
  expect(html).toContain('href="/people/appointments"');
});

test("PeoplePageTabs hides my team tab when the reader lacks team access", () => {
  state.access = { is_ops: false, entries: [] };
  const html = renderToStaticMarkup(<PeoplePageTabs current="appointments" onRoute="/people/appointments" />);
  expect(html).not.toContain(t("team.title"));
  expect(html).toContain('href="/people"');
  expect(html).toContain('href="/people/appointments"');
  expect(html).toContain('aria-current="page"');
});
