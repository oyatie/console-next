// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from "@tanstack/react-router";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { readIdentity } from "../../../lib/query";
import { Home } from "../Home";
import type { AttentionInboxResponse } from "../domain/inbox-filter";

const view = vi.hoisted(() => ({ pages: [] as AttentionInboxResponse[] }));
vi.mock("@tanstack/react-query", async original => ({
  ...await original<typeof import("@tanstack/react-query")>(),
  useQuery: (options: Parameters<typeof readIdentity>[0]) => {
    const path = String(JSON.parse(readIdentity(options))[0]);
    if (path === "/api/v1/users/me") return { data: { display_name: "사용자" }, isPending: false, isFetching: false, error: null, isSuccess: true };
    if (path === "/api/v1/access/me") return { data: { is_ops: false, entries: [] }, isPending: false, isFetching: false, error: null, isSuccess: true };
    return { data: undefined, isPending: false, isFetching: false, error: null, isSuccess: false };
  },
  useInfiniteQuery: () => ({
    data: { pages: view.pages }, isPending: false, isFetching: false, isSuccess: true, isPlaceholderData: false,
    dataUpdatedAt: 1, error: null, hasNextPage: true, isFetchingNextPage: false, fetchNextPage: vi.fn(), refetch: vi.fn(),
  }),
}));
function page(count: number, prefix = "preview"): AttentionInboxResponse {
  return {
    items: Array.from({ length: count }, (_, i) => ({ id: `${prefix}-${i}`, kind: "register_review", lane: "turn", title: `${prefix}-${i}`, ref: "", urg: "wait", dueTone: "neutral", done: false, days_remaining: null, links: [] })),
    total: count, total_is_exact: true, next_cursor: "cursor", unavailable: [], available_filters: ["turn", "scheduled"],
    counts: { turn: { total: count, total_is_exact: false }, scheduled: { total: 0, total_is_exact: true } }, upcoming: [], has_work: true, quick_starts: [], as_of: "2026-10-27T00:00:00Z",
  };
}
beforeAll(() => loadCatalog("ko"));
beforeEach(() => { view.pages = [page(12), page(1, "later-page")]; });
const html = () => {
  const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ["/"] }) });
  return renderToStaticMarkup(<RouterContextProvider router={router}><Home /></RouterContextProvider>);
};
test("Home caps the worklist preview to 10 rows and links to the full inbox", () => {
  const markup = html();
  expect(markup).toContain('data-pattern="worklist"');
  expect(markup.match(/<tr data-id=/g)).toHaveLength(10);
  expect(markup).not.toContain("later-page");
  expect(markup).not.toContain(`>${t("home.inbox.more")}<`);
  expect(markup).toContain(t("home.worklist.moreCount", { count: 3 }));
  expect(markup).toContain(`href="/inbox">${t("home.inbox.viewInbox")}`);
});

test("Home offers server-counted attention filters in place", () => {
  view.pages = [{
    ...page(7),
    attention_filters: [
      { key: "all", total: 7, total_is_exact: true },
      { key: "approvals", total: 2, total_is_exact: true },
      { key: "today", total: 1, total_is_exact: true },
      { key: "overdue", total: 1, total_is_exact: false },
      { key: "future", total: 99, total_is_exact: true } as never,
    ],
  }];
  const markup = html();
  for (const label of ["전체", "결재", "오늘", "기한 지남"]) expect(markup).toContain(`>${label}<`);
  expect(markup).toContain('aria-pressed="true"');
  expect(markup).toContain("1+");
  expect(markup).not.toContain("home.attention.future");
  expect(markup).not.toContain('href="/inbox?tab=scheduled"');
  expect(markup).toContain(`href="/inbox">${t("home.inbox.viewInbox")}`);
});

test.each([
  [false, [], false],
  [false, ["waiting"], true],
  [true, [], true],
] as const)("Home offers attention chips only when it serves work or a personal filter while keeping the inbox link (%s, %j)", (hasWork, filters, visible) => {
  view.pages = [{ ...page(0), has_work: hasWork, available_filters: [...filters], attention_filters: [{ key: "all", total: 0, total_is_exact: true }] }];
  const markup = html();
  expect(markup).toContain('href="/inbox"');
  expect(markup.includes(`aria-label="${t("home.attention.label")}"`)).toBe(visible);
});

test.each([
  { state: "absent", attention_filters: undefined },
  { state: "empty", attention_filters: [] },
])("Home omits the attention chip bar and keeps the queue and inbox link when attention filters are $state", ({ attention_filters }) => {
  view.pages = [{ ...page(7), attention_filters, available_filters: ["turn", "scheduled", "waiting", "deadlines", "failures"], counts: {
    turn: { total: 31, total_is_exact: false }, scheduled: { total: 0, total_is_exact: true },
    waiting: { total: 2, total_is_exact: true }, deadlines: { total: 1, total_is_exact: true }, failures: { total: 0, total_is_exact: true },
  } }];
  const markup = html();
  expect(markup).not.toContain(`aria-label="${t("home.attention.label")}"`);
  expect(markup).toContain(`href="/inbox">${t("home.inbox.viewInbox")}`);
  expect(markup.match(/<tr data-id=/g)).toHaveLength(7);
});
