import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ApiError } from "@console/api";
import { loadCatalog, t } from "@console/i18n";
import { LineStripContext } from "./line-strip-context";
import { QueryState } from "./query-state";
import { queryView, readGroup } from "./query-view";
import { SidePanel } from "../../ui/side-panel/side-panel";
import type { ReadLayout } from "../../ui/skeleton/skeleton";

beforeAll(() => loadCatalog("ko"));
const network = vi.hoisted(() => ({ online: true }));
vi.mock("./use-online", () => ({ useOnline: () => network.online }));
afterEach(() => { network.online = true; });

test("a browser offline event marks a successful cached read without waiting for a refetch", async () => {
  network.online = false;
  const html = await markup({ isPending: false, error: null, data: "last good record", refetch: () => {} });
  expect(html).toContain("last good record");
  expect(html).toContain(t("common.read.offline"));
});

test("where the window says that the line is gone, no read says it again", async () => {
  network.online = false;
  const held = (data: string | undefined) => <LineStripContext value={true}><QueryState q={{ isPending: data === undefined, error: null, data, refetch: () => {} }}>{value => <span>{value}</span>}</QueryState></LineStripContext>;
  expect(renderToStaticMarkup(held("last good record"))).toContain("last good record");
  expect(renderToStaticMarkup(held("last good record"))).not.toContain(t("common.read.offline"));
  // A read without an answer keeps its place until the line brings one.
  expect(renderToStaticMarkup(held(undefined))).toContain('data-bone="line"');
  expect(renderToStaticMarkup(held(undefined))).not.toContain(t("common.read.offline"));
});

test("a missing read shows its catalog reason without a server fallback", async () => {
  const error = new ApiError(404, "scope_not_found", "server fallback", [], undefined, true);
  const html = await markup({ isPending: false, error, data: undefined, refetch: () => {} },
    code => code === "scope_not_found" ? t("attendance.refusal.scope_not_found") : undefined);
  expect(html).toContain(t("attendance.refusal.scope_not_found"));
  expect(html).not.toContain("server fallback");
});

type Read = { isPending: boolean; error: unknown; data: string | undefined; refetch: () => unknown; fetchStatus?: "paused"; isPlaceholderData?: boolean };
async function markup(q: Read, own?: (code: string) => string | undefined, keepOnLoss = false, panel = false, failedActions?: ReactNode, loading?: ReactNode, layout?: ReadLayout) {
  const content = <QueryState q={q} own={own} keepOnLoss={keepOnLoss} failedActions={failedActions} loading={loading} layout={layout}>{value => <span>{value}</span>}</QueryState>;
  const root = createRootRoute({ component: () => panel ? <SidePanel open title="Record" onClose={() => {}}>{content}</SidePanel> : content });
  const router = createRouter({ routeTree: root, history: createMemoryHistory({ initialEntries: ["/"] }) });
  await router.load();
  return renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><RouterProvider router={router} /></QueryClientProvider>);
}

test.each([
  [true, undefined, null, "loading"],
  [false, "loaded", null, "ready"],
  [false, undefined, new ApiError(404, "not_found", "missing"), "not-found"],
  [false, "private cached record", new ApiError(403, "forbidden", "denied"), "denied"],
  [false, "removed cached record", new ApiError(404, "not_found", "missing"), "not-found"],
  [false, undefined, new ApiError(503, "service_unavailable", "unavailable"), "failed"],
  [false, undefined, new TypeError("Failed to fetch"), "failed"],
  [false, "last good record", new TypeError("Failed to fetch"), "stale"],
] as const)("the state contract: pending=%s data=%s error=%s → %s", (isPending, data, error, expected) => {
  expect(queryView({ isPending, data, error })).toBe(expected);
});

test("an embedded held read is one announced line without a page layout", async () => {
  const html = await markup({ isPending: true, error: null, data: undefined, refetch: () => {} });
  expect(html).toContain('aria-busy="true"');
  expect(html).toContain('data-bone="line"');
  expect(html.match(/data-bone=/g)).toHaveLength(1);
  expect(html).not.toContain("data-read-layout");
  expect(html).toContain(t("common.loading"));
});

test("null loading suppresses the default skeleton", async () => {
  const html = await markup({ isPending: true, error: null, data: undefined, refetch: () => {} }, undefined, false, false, undefined, null);
  expect(html).toBe("");
});

test("a failed first read keeps its loading shape's room hidden from assistive tech and out of reach", async () => {
  const html = await markup({ isPending: false, error: new ApiError(503, "service_unavailable", "unavailable", []), data: undefined, refetch: () => {} }, undefined, false, false, undefined, undefined, "form");
  // The room is the loading shape itself, so nobody may read it as a status or reach into it.
  expect(html).toMatch(/<div [^>]*aria-hidden="true" inert=""><div class="page" data-read-layout="form"/);
  expect(html).toContain(t("common.retry"));
});

test("a failed read offers retry and its server support reference", async () => {
  const html = await markup({ isPending: false, error: new ApiError(503, "service_unavailable", "unavailable", [], "read-reference"), data: undefined, refetch: () => {} });
  expect(html).toContain(t("common.retry"));
  expect(html).toContain(t("common.supportReference"));
  expect(html).toContain("read-reference");
});

test("a paused read keeps last good data visibly marked, with retry", async () => {
  const html = await markup({ isPending: false, fetchStatus: "paused", error: null, data: "last good record", refetch: () => {} });
  expect(html).toContain("last good record");
  expect(html).toContain(t("common.read.offline"));
  expect(html).toContain(t("common.retry"));
});

test("missing records have a distinct state and a way back", async () => {
  const html = await markup({ isPending: false, error: new ApiError(404, "not_found", "missing"), data: undefined, refetch: () => {} });
  expect(html).toContain(t("common.read.notFound.title"));
  expect(html).toContain('href="/"');
  expect(html).not.toContain(t("common.loadFailed.title"));
});

test.each(["forbidden", "out_of_scope", "scope_tenant_wide_only"])("%s shows the shared grant remedy and hides cached records", async code => {
  const html = await markup({ isPending: false, error: new ApiError(403, code, "denied"), data: "private cached record", refetch: () => {} });
  expect(html).toContain(t("common.denied.title.plain"));
  expect(html).toContain(t("common.denied.granters.unavailable"));
  expect(html).not.toContain("private cached record");
});

test("empty data is a successful read, never a refusal inferred from a count", () => {
  expect(queryView({ isPending: false, error: null, data: [] })).toBe("ready");
});

test.each(["forbidden", "out_of_scope", "scope_tenant_wide_only"])("%s inside a panel refuses only the record and retains its support reference", async code => {
  const html = await markup({ isPending: false, error: new ApiError(403, code, "denied", [], "panel-refusal"), data: "private cached record", refetch: () => {} }, undefined, false, true);
  expect(html).toContain("이 항목에 접근 권한이 없습니다");
  expect(html).toContain("panel-refusal");
  expect(html).not.toContain(t("common.denied.title.plain"));
  expect(html).not.toContain(t("common.denied.request"));
  expect(html).not.toContain('href="/"');
  expect(html).not.toContain("private cached record");
});

test("a required read's failure wins over a held sibling and retries both", async () => {
  let retries = 0;
  const held = { isPending: true, data: undefined, error: null, refetch: () => retries++ };
  const failed = { isPending: false, data: undefined, error: new ApiError(503, "service_unavailable", "unavailable"), refetch: () => retries++ };
  const grouped = readGroup([held, failed]);
  expect(queryView(grouped)).toBe("failed");
  await grouped.refetch();
  expect(retries).toBe(2);
});

test("a grouped denial takes precedence over a transient failure with cached data", () => {
  const read = { isPending: false, data: "cached", refetch: () => {} };
  expect(queryView(readGroup([
    { ...read, error: new ApiError(503, "service_unavailable", "unavailable") },
    { ...read, error: new ApiError(403, "forbidden", "denied") },
  ]))).toBe("denied");
});

test.each([403, 404])("an opted-in loaded record stays readable after a %s refetch", async status => {
  const html = await markup({ isPending: false, error: new ApiError(status, status === 403 ? "forbidden" : "not_found", "lost"), data: "loaded record", refetch: () => {} }, undefined, true);
  expect(html).toContain("loaded record");
  expect(html).toContain(t(status === 404 ? "live.notice.gone" : "live.notice.no_access"));
  expect(html).toContain('inert=""');
  expect(html).not.toContain(t("common.denied.title.plain"));
});


test("a previous answer is ready and its region stays busy during a changed-key read", async () => {
  const html = await markup({ isPending: false, isPlaceholderData: true, error: null, data: "last good record", refetch: () => {} });
  expect(html).toContain("last good record");
  expect(html).toContain('aria-busy="true"');
  expect(html).not.toContain("data-bone");
});

test("a required read group carries placeholder status to the region", () => {
  const read = { isPending: false, data: "cached", error: null, refetch: () => {}, isPlaceholderData: true };
  const group = readGroup([read]);
  expect(group).toHaveProperty("isPlaceholderData", true);
  expect(queryView(group)).toBe("ready");
});


test("a first-read failure keeps additional actions beside retry, never in ready or stale content", async () => {
  const q = { isPending: false, error: new ApiError(503, "service_unavailable", "unavailable"), data: undefined, refetch: () => {} };
  const unavailable = "create unavailable";
  const actions = <span>{unavailable}</span>;
  const html = await markup(q, undefined, false, false, actions);
  expect(html).toMatch(new RegExp(`class="state__actions"><button[^>]*>${t("common.retry")}</button><span>create unavailable</span></div>`));
  for (const read of [{ ...q, data: "cached" }, { ...q, data: "ready", error: null }, { ...q, error: new ApiError(403, "forbidden", "denied") }]) {
    expect(await markup(read, undefined, false, false, actions)).not.toContain("create unavailable");
  }
});
