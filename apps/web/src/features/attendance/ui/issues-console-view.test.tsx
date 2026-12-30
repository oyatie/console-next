// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test, vi } from "vitest";
import { loadCatalog } from "@console/i18n";
import { queryPath } from "../../../lib/query";
import { myAccessQuery } from "../../../reference/authz/api";
import { IssuesConsoleView } from "./issues-console-view";

const state = vi.hoisted(() => ({ wp: undefined as string | undefined, whole: true, asked: undefined as unknown[] | undefined, enabled: false }));
vi.mock("../api", async original => {
  const api = await original<typeof import("../api")>();
  return { ...api, exceptionsQuery: (...asked: Parameters<typeof api.exceptionsQuery>) => (state.asked = asked, api.exceptionsQuery(...asked)) };
});
vi.mock("@tanstack/react-router", () => ({
  Link: () => null,
  useLocation: () => "entry",
  getRouteApi: () => ({ useSearch: () => ({ month: "2026-10", wp: state.wp }), useNavigate: () => vi.fn() }),
}));
vi.mock("./attendance-head", () => ({ AttendanceTabNav: () => null }));
vi.mock("./scope-picker", () => ({ ScopePicker: () => null }));
vi.mock("./use-attendance-phase-line", () => ({ useAttendancePhaseLine: () => null }));
vi.mock("@tanstack/react-query", async original => ({
  ...await original<object>(),
  useQuery: (query: Parameters<typeof queryPath>[0]) => ({
    isPending: false, error: null, refetch: vi.fn(),
    data: queryPath(query) === queryPath(myAccessQuery)
      ? { is_ops: false, entries: [{ grant_id: "grant", domain: "hr_basic", level: "view", enforcement: "ENFORCED", scope: { kind: state.whole ? "TENANT" : "WORKPLACE" } }] }
      : { nodes: ["first", "second"].map(name => ({ kind: "WORKPLACE", id: name, branch_id: `${name}-branch`, name })) },
  }),
  useInfiniteQuery: (query: { enabled: boolean }) => {
    state.enabled = query.enabled;
    return { isPending: false, error: null, refetch: vi.fn(), data: { pages: [{ total: 0, items: [] }] } };
  },
}));
beforeAll(() => loadCatalog("ko"));

test.each([
  ["the whole company", true, undefined, undefined],
  ["the first workplace", false, undefined, "first-branch"],
  ["the picked workplace", false, "second", "second-branch"],
] as const)("the issues are asked for %s", (_, whole, wp, branch) => {
  Object.assign(state, { whole, wp });
  renderToStaticMarkup(<IssuesConsoleView />);
  expect(state).toMatchObject({ asked: ["2026-10", branch], enabled: true });
});
