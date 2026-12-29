// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as dom, type Page } from "@playwright/test";
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { dropRoutes, openBrowserTestPage, startHarness } from "../../../lib/browser-test";

let mounted: Awaited<ReturnType<typeof startHarness>>, page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await startHarness("bulk-page-again", `
    import React from "react";
    import { createRoot } from "react-dom/client";
    import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
    import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
    import { configure } from "@console/api";
    import { loadCatalog } from "@console/i18n";
    import { BulkPage } from "/apps/web/src/features/people/ui/bulk-page.tsx";
    import { bulkSelection } from "/apps/web/src/features/people/ui/use-bulk-selection.ts";
    import "/apps/web/src/app.css";
    await loadCatalog("ko");
    configure({ baseUrl: location.origin, refresh: { kind: "cookie" }, passkeys: { get: async () => null, create: async () => null } });
    bulkSelection.set(new Map([["a", "Person A"], ["b", "Person B"]].slice(0, Number(new URLSearchParams(location.search).get("people")))));
    const root = createRootRoute();
    const app = createRoute({ getParentRoute: () => root, id: "app" });
    const bulk = createRoute({ getParentRoute: () => app, path: "/people/bulk", component: BulkPage });
    const router = createRouter({ routeTree: root.addChildren([app.addChildren([bulk])]), history: createMemoryHistory({ initialEntries: ["/people/bulk"] }) });
    createRoot(document.getElementById("root")).render(
      React.createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) }, React.createElement(RouterProvider, { router })));
  `);
  page = mounted.page;
  await page.setViewportSize({ width: 1440, height: 900 });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

// The server as far as a bulk transfer meets it: people with a version, one open set, and what each key's order came to.
const unit = (id: string, name: string) => ({ id, name, parentId: "company", kind: "SITE", status: "ACTIVE", headcount: 3 });
const units = [{ ...unit("company", "Hanbit"), parentId: null, kind: "COMPANY" }, unit("seoul", "Seoul"), unit("busan", "Busan")];
type Line = { id: string; employee_id: string; to_org_unit_id: string; expected_head_version: number };
let people: Map<string, { at: string | null; head: number }>, set: { id: string; lines: Line[] }, orders: Map<string, unknown>, recorded: string[], commits: { key: string; set: string }[];
/** How the next answers to a commit are lost on their way, after the server has done its part. */
let lose: number;
const place = (id: string, at: string) => people.set(id, { at, head: people.get(id)!.head + 1 });
const item = (id: string) => {
  const at = units.find((u) => u.id === people.get(id)!.at);
  return { id, name: `Person ${id.toUpperCase()}`, employee_number: `E-${id}`, company: "Hanbit", legal_entity_id: "entity", workplace_id: at?.id ?? null, worksite_name: at?.name, org_unit_id: at?.id ?? null, org_unit: at?.name, status: "ACTIVE", employment_type: "REGULAR", next_event: null };
};
const refuse = (code: string, refusals: unknown[] = [], status = 409) => ({ status, json: { error: { code, message: "", refusals } } });
function commit(key: string, id: string) {
  commits.push({ key, set: id });
  if (orders.has(key)) return orders.get(key) as { json: unknown };
  const stale = set.lines.filter((l) => l.expected_head_version !== people.get(l.employee_id)!.head);
  const answer = stale.length ? refuse("stale_record", stale.map(({ id: line_id, employee_id }) => ({ line_id, employee_id })))
    : { json: { batch_id: `batch-${id}`, items: set.lines.map((l) => ({ employee_id: l.employee_id, state: "APPLIED" })) } };
  orders.set(key, stale.length ? refuse("command_settled") : answer);
  if (!stale.length) {
    for (const l of set.lines) { place(l.employee_id, l.to_org_unit_id); recorded.push(l.employee_id); }
    set = { id: `set-${commits.length + 1}`, lines: [] };
  }
  return answer;
}
beforeEach(async () => {
  [people, set, orders, recorded, commits, lose] = [new Map([["a", { at: null, head: 0 }], ["b", { at: "seoul", head: 4 }]]), { id: "set-1", lines: [] }, new Map(), [], [], 0];
  await dropRoutes(page);
  await page.route(({ pathname }) => pathname.startsWith("/api/"), async (route) => {
    const request = route.request(), url = new URL(request.url()), path = url.pathname.replace("/api/v1", "");
    const parts = path.split("/");
    if (path === "/employees") return route.fulfill({ json: { items: (url.searchParams.get("ids") ?? "").split(",").filter((id) => people.has(id)).map(item), next_cursor: null, total: 1 } });
    if (path === "/change-sets") return route.fulfill({ json: { ...set, intent: "TRANSFER" } });
    if (parts[3] === "lines" && request.method() === "DELETE") return (set.lines = set.lines.filter((l) => l.id !== parts[4])), route.fulfill({ status: 204 });
    if (parts[3] === "lines") {
      const line = request.postDataJSON() as Line;
      set.lines = [...set.lines.filter((l) => l.employee_id !== line.employee_id), { ...line, id: `line-${line.employee_id}`, expected_head_version: line.expected_head_version ?? people.get(line.employee_id)!.head }];
      return route.fulfill({ json: line });
    }
    if (parts[3] === "commit") {
      const answer = commit(request.headers()["idempotency-key"]!, parts[2]!);
      return lose-- > 0 ? route.abort() : route.fulfill(answer);
    }
    const fixed: Record<string, unknown> = {
      "/access/me": { is_ops: true, entries: [], decisions: { bulk_appointment: true } },
      "/org-structure": { phase: "SETUP", entities: [] }, "/org-units": { items: units },
      "/onboarding/checklist": { phase: "SETUP", steps: [], done: 0, total: 0 },
    };
    return route.fulfill({ json: fixed[path] ?? { items: [] } });
  });
});

const orderButton = (count: number) => page.getByRole("button", { name: new RegExp(`${count}`) }).and(page.locator(".btn--primary"));
const band = () => page.getByRole("alert").filter({ hasText: t("bulk.stale.title", { count: 1 }) });
const open = async (count: number) => {
  await openBrowserTestPage(page, `${mounted.url}?people=${count}`, page.getByRole("row", { name: /Person A/ }));
  await page.getByRole("button", { name: t("enum.lifecycleEvent.TRANSFER"), exact: true }).click();
  await page.getByText("Busan").first().click();
};

test("somebody placed since the page showed them is not sent; the page says what changed, and the next press orders them", async () => {
  await open(1);
  place("a", "seoul");
  await orderButton(1).click();
  await dom(band()).toBeVisible();
  const none = t("empCard.none");
  await dom(page.getByRole("row", { name: /Person A/ })).toContainText(`${t("people.field.workplace")}: ${none} → Seoul, ${t("people.field.unit")}: ${none} → Seoul`);
  // Without the one refused nobody is left, so there is nothing to offer.
  await dom(band().getByRole("button")).toHaveCount(0);
  expect(commits).toEqual([]);
  await orderButton(1).click();
  await dom(page.getByText(t("bulk.notice.open"))).toBeVisible();
  expect(recorded).toEqual(["a"]);
}, 60_000);

test("a record that changes as the order goes out is refused by the server, and the next press is a new order", async () => {
  await open(1);
  // The line an earlier order left in the open set holds the version of a record long past.
  set.lines = [{ id: "line-a", employee_id: "a", to_org_unit_id: "busan", expected_head_version: -1 }];
  await page.route("**/change-sets/*/commit", async (route) => {
    if (commits.length === 0) place("a", "seoul");
    await route.fallback();
  });
  await orderButton(1).click();
  await dom(band()).toBeVisible();
  await dom(page.getByRole("row", { name: /Person A/ })).toContainText("→ Seoul");
  await orderButton(1).click();
  await dom(page.getByText(t("bulk.notice.open"))).toBeVisible();
  expect(recorded).toEqual(["a"]);
  expect(new Set(commits.map((c) => c.key)).size).toBe(2);
}, 60_000);

test("the others go without the one whose record changed, and the button says so", async () => {
  await open(2);
  place("a", "seoul");
  await orderButton(2).click();
  await band().getByRole("button", { name: t("bulk.retryWithout", { count: 1 }), exact: true }).click();
  await dom(page.getByText(t("bulk.notice.open"))).toBeVisible();
  expect(recorded).toEqual(["b"]);
}, 60_000);

test("an order whose answer is lost is only checked, under its key, until it is known, and nobody is ordered twice", async () => {
  await open(2);
  lose = 2;
  await orderButton(2).click();
  const check = page.getByRole("button", { name: t("bulk.lost.check"), exact: true });
  for (const sent of [1, 2]) {
    await expect.poll(() => commits.length).toBe(sent);
    await dom(check).toBeVisible();
    await dom(orderButton(2)).toHaveCount(0);
    await check.click();
  }
  await dom(page.getByText(t("bulk.notice.open"))).toBeVisible();
  expect(new Set(commits.map((c) => `${c.set} ${c.key}`)).size).toBe(1);
  expect(commits).toHaveLength(3);
  expect(recorded).toEqual(["a", "b"]);
}, 60_000);
