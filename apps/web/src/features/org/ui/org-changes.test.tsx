// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { useQuery } from "@tanstack/react-query";
import { orgChangeCountsQuery } from "../api/counts";
import { OrgChanges } from "./org-changes";
const search = vi.hoisted(() => ({ now: {} as Record<string, unknown> }));
vi.mock("@tanstack/react-router", () => ({
  getRouteApi: () => ({ useSearch: () => ({ effective_from: "2026-11-01", effective_to: "2026-11-30", ...search.now }), useNavigate: () => vi.fn() }),
  Link: ({ children, search: to, "aria-current": current }: { children: import("react").ReactNode; search?: { filter?: string; effective_from?: string }; "aria-current"?: "page" }) => <span role="link" data-to={to?.filter ?? "open"} data-range={to?.effective_from ?? ""} aria-current={current}>{children}</span>,
}));
const state = vi.hoisted(() => ({
  routed: false,
  counts: { data: undefined as Record<string, number> | undefined, isError: false, isPending: true, error: null as unknown },
  list: { data: { items: [] as object[], total: 0 }, isError: false, isPending: false, isPlaceholderData: false, error: null as unknown },
  mine: { data: { items: [], total: 0 } as { items: []; total: number } | undefined, isError: false },
}));
vi.mock("@tanstack/react-query", () => ({
  keepPreviousData: vi.fn(),
  useQueries: () => Array.from({ length: 7 }, () => state.counts),
  useQuery: vi.fn(),
}));
vi.mock("../../../lib/react/query-state", () => ({
  QueryState: ({ q, children }: { q: { isError: boolean; data?: unknown }; children?: (d: unknown) => import("react").ReactNode }) =>
    q.isError ? <div role="alert" /> : (children?.(q.data) ?? null),
}));
vi.mock("./use-change-names", () => ({ useChangeNames: () => ({}) }));
vi.mock("./use-org-routed", () => ({ useOrgRouted: () => state.routed }));
beforeAll(() => loadCatalog("ko"));
beforeEach(() => {
  vi.mocked(useQuery).mockReset().mockImplementationOnce(() => state.counts as never).mockImplementationOnce(() => state.list as never).mockImplementation(() => state.mine as never);
  Object.assign(state.counts, { data: undefined, isError: false, isPending: true, error: null });
  search.now = {};
  state.routed = false;
  Object.assign(state.list, { data: { items: [], total: 0 }, isError: false, isPending: false, isPlaceholderData: false, error: null });
  Object.assign(state.mine, { data: { items: [], total: 0 }, isError: false });
});
test("the removable period filter shows both dates", () => {
  const html = renderToStaticMarkup(<OrgChanges />);
  expect(html).toContain("2026. 11. 01.");
  expect(html).toContain("2026. 11. 30.");
  expect(html).toContain(t("asof.clearRange"));
});
test("without a period the filter stays in place and says so", () => {
  search.now = { effective_from: undefined, effective_to: undefined };
  const html = renderToStaticMarkup(<OrgChanges />);
  expect(html).toContain(`aria-label="${t("orgChange.date")} ${t("common.dateRange.all")}"`);
  expect(html).not.toContain(t("asof.clearRange"));
});
test("each lane and the history is a link, and the open one is marked", () => {
  search.now = { filter: "ready" };
  const html = tabs();
  expect([...html.matchAll(/data-to="(\w+)"/g)].map(m => m[1])).toEqual(["open", "mine", "ready", "done", "closed", "all", "history"]);
  expect([...html.matchAll(/data-to="(\w+)" data-range="[^"]*" aria-current="page"/g)].map(m => m[1])).toEqual(["ready"]);
});
test("a change in approval says whose decision it waits on", () => {
  const change = (id: string, waitingOn?: object) => ({ id, code: id, kind: "NEW", status: waitingOn ? "IN_APPROVAL" : "DRAFT", target: { kind: "ORG_UNIT", ref: "u", label: "Assembly 3" }, effectiveDate: "2026-12-01",
    reason: "", headcount: 0, siteCount: 0, teamCount: 0, draftedBy: "me", draftedByName: "Mun Seoyeon", createdAt: "2026-11-09T00:00:00Z", updatedAt: "2026-11-09T00:00:00Z", waitingOn });
  state.list.data = { items: [change("OC-1", { roleKey: "hr", assignedUserName: "Han Jungwoo" }), change("OC-2", { roleKey: "finance" }), change("OC-3"),
    change("OC-4", { roleKey: "hr", assignedUserName: "Han Jungwoo", assignedDelegateName: "Kim Dongsu" })], total: 4 };
  const rows = renderToStaticMarkup(<OrgChanges />).match(/<tr data-id.*?<\/tr>/gs)!;
  expect(rows[0]).toContain("Han Jungwoo");
  expect(rows[1]).toContain(t("enum.approvalRole.finance"));
  expect(rows[2]).not.toContain(t("enum.approvalRole.hr"));
  // The absent approver's delegate decides, so the row waits on them.
  expect(rows[3]).toContain(t("orgChange.delegate", { name: "Kim Dongsu", for: "Han Jungwoo" }));
  expect(rows[0]).toContain("09:00</time>");
  expect(rows.join()).not.toContain("KST");
});
test("the history draws its own page under the same lanes, with no filter by a date its batches do not have", () => {
  search.now = { filter: "history" };
  const html = renderToStaticMarkup(<OrgChanges history={({ views, tools }) => <section>{views}{tools}</section>} />);
  expect(html).toMatch(/^<section>/);
  expect(html).toContain('data-to="history" data-range="" aria-current="page"');
  expect(html).not.toContain(t("orgChange.date"));
  const counted = vi.mocked(useQuery).mock.calls[0]![0] as { queryKey: unknown };
  expect(counted.queryKey).toEqual(orgChangeCountsQuery().queryKey);
});
test.each([true, false])("the history is told whether changes go through approval (%s), which decides how it names their author", (routed) => {
  search.now = { filter: "history" };
  state.routed = routed;
  const told = vi.fn(() => null);
  renderToStaticMarkup(<OrgChanges history={told} />);
  expect(told).toHaveBeenCalledWith(expect.objectContaining({ routed }));
});
test("a lane keeps the date range and the history drops it", () => {
  const html = tabs();
  expect(html).toContain('data-to="ready" data-range="2026-11-01"');
  expect(html).toContain('data-to="history" data-range=""');
});
const tabs = () => renderToStaticMarkup(<OrgChanges />).match(/<nav [^>]*>(.*?)<\/nav>/s)![1]!;
test("loading counts never render a digit in the tabs", () => {
  expect(tabs().replace(/<[^>]+>/g, "")).not.toMatch(/\d/);
});
test("failed counts show the shared failed marker instead of zero", () => {
  Object.assign(state.counts, { data: { open: 0, mine: 0, approval: 0, ready: 0, done: 0, closed: 0, all: 0 }, isError: true, isPending: false, error: new Error("count read failed") });
  const html = tabs();
  expect(html.replace(/<[^>]+>/g, "")).not.toMatch(/\d/);
  expect(html).toContain("—</span>");
  expect(html).toContain("title=");
});
test.each(["loading", "failed"])("a %s list keeps every lane in reach", (status) => {
  Object.assign(state.list, { isPending: status === "loading", isError: status === "failed" });
  expect(tabs().match(/data-to=/g)).toHaveLength(7);
});
test.each([false, true])("a failed mine read marks only the open count failed with cached data %s", cached => {
  state.counts.data = { open: 2, mine: 3, approval: 0, ready: 1, done: 1, closed: 0, all: 3 };
  Object.assign(state.mine, { data: cached ? { items: [], total: 0 } : undefined, isError: true });
  const html = tabs();
  expect(html.match(/—<\/span>/g)).toHaveLength(1);
  expect(html).toContain(`title="${t("orgChange.list.countFailed")}"`);
});
test.each([false, true])("failed counts show one error region when the list failure is %s", failedList => {
  Object.assign(state.counts, { isError: true, isPending: false, error: new Error("count read failed") });
  Object.assign(state.list, { isError: failedList });
  const html = renderToStaticMarkup(<OrgChanges />);
  expect(html.match(/role="alert"/g)).toHaveLength(1);
  expect(html.match(/—<\/span>/g)).toHaveLength(6);
});

test.each(["pending", "error"])("the open count stays unknown while personal redrafts are %s", status => {
  state.counts.data = { open: 0, mine: 0, approval: 0, ready: 0, done: 0, closed: 0, all: 0 };
  Object.assign(state.mine, { data: undefined, isError: status === "error" });
  const text = tabs().replace(/<[^>]*>/g, "");
  expect(text).not.toMatch(/진행 중\s*0/);
});

test.each([0, 2000])("successful tab counts still show the server total %i", total => {
  state.counts.data = { open: total, mine: total, approval: total, ready: total, done: total, closed: total, all: total };
  expect(tabs().replace(/<[^>]*>/g, "")).toMatch(new RegExp(`전체\\s*${total.toLocaleString("ko-KR")}`));
});
