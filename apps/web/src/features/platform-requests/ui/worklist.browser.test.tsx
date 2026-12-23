// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";
import type { RequestEvent } from "../api";
import { requestsHarness } from "./requests.browser-fixture";

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("request-worklist", requestsHarness);
  h.page.setDefaultTimeout(9000);
}, 60_000);
beforeEach(() => h.page.unrouteAll({ behavior: "wait" }));
afterAll(async () => { await h?.close(); });

const now = "2026-12-21T00:00:00Z";
const org = { id: "customer-id", name: "Customer", slug: "customer", status: "ACTIVE" };
const button = (name: string) => h.page.getByRole("button", { name, exact: true });
const heading = () => h.page.getByRole("heading", { name: t("cases.waiting"), exact: true });

type Row = { request_id: string; assignment: string };
/** A worklist the test can empty while it is open: one row a page, its cursor the next page's number. */
async function worklist(pages: Row[][]) {
  const { page } = h;
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.route("**/api/platform/orgs", route => route.fulfill({ json: [org] }));
  await page.route("**/api/platform/requests/waiting*", route => {
    if (route.request().method() === "PUT") {
      const body = route.request().postDataJSON();
      // Claiming "kept" leaves its row on the page; any other claimed row leaves it.
      for (const rows of pages) rows.splice(0, rows.length, ...rows.filter(row => row.request_id !== body.request_id || row.request_id === "kept"));
      for (const row of pages.flat()) if (row.request_id === body.request_id) row.assignment = "MINE";
      return route.fulfill({ json: { position: body.position, assignment_version: 1, claimed: true } });
    }
    const at = Number(new URL(route.request().url()).searchParams.get("after") ?? 0);
    return route.fulfill({ json: {
      items: pages[at]!.map(row => ({ org_id: org.id, position: "7", assignment_version: 0, waiting_since: now, wait_minutes: 10, ...row })),
      after: pages[at]!.length && at + 1 < pages.length ? String(at + 1) : null,
    } });
  });
  await openBrowserTestPage(page, h.url + "?operator", page.locator("#account"));
  await page.locator("#account").click();
  await button(t("cases.queue")).click();
}

test("an emptied later page returns to the last page with rows, with focus on the list", async () => {
  const { page } = h;
  const row = (request_id: string) => ({ request_id, assignment: "AVAILABLE" });
  const pages = [[row("first")], [row("second")], [row("third")]];
  await worklist(pages);
  await expect(page.getByText("first", { exact: true })).toBeVisible();
  await button(t("cases.refresh")).press("Enter");
  await expect(button(t("cases.refresh"))).toBeEnabled();
  await expect(button(t("cases.refresh"))).toBeFocused();
  await button(t("cases.next")).press("Enter");
  await expect(page.getByText("second", { exact: true })).toBeVisible();
  await expect(heading()).toBeFocused();
  await button(t("cases.next")).press("Enter");
  await expect(page.getByText("third", { exact: true })).toBeVisible();
  // A colleague answers the middle page while this operator claims the last row.
  pages[1]!.length = 0;
  await button(t("cases.claim")).press("Enter");
  await expect(page.getByText("first", { exact: true })).toBeVisible();
  await expect(page.getByText("third", { exact: true })).toHaveCount(0);
  await expect(button(t("cases.previous"))).toHaveCount(0);
  await expect(heading()).toBeFocused();
  // Reading on continues from the list, not from the top of the page.
  await page.keyboard.press("Tab");
  await expect(button(t("cases.refresh"))).toBeFocused();
}, 60_000);

test("a claimed row that stays keeps focus on its button", async () => {
  await worklist([[{ request_id: "kept", assignment: "AVAILABLE" }]]);
  await button(t("cases.claim")).press("Enter");
  await expect(button(t("cases.release"))).toBeEnabled();
  await expect(button(t("cases.release"))).toBeFocused();
}, 60_000);

test("a claim state or decision from a newer server is left out, not shown as another one or as a code", async () => {
  const { page } = h;
  await worklist([[{ request_id: "newer", assignment: "ESCALATED" }]]);
  await expect(button(t("cases.view"))).toBeVisible();
  for (const state of ["cases.available", "cases.handling", "cases.another"] as const) {
    await expect(page.getByRole("article").getByText(t(state), { exact: true })).toHaveCount(0);
  }
  await expect(button(t("cases.claim"))).toHaveCount(0);

  await conversations([event("newer", "FEATURE", { vendor: true, disposition: "DEFERRED", last_disposition: "DEFERRED" })]);
  await expect(page.getByText("About newer")).toBeVisible();
  expect(await page.getByRole("dialog").innerText()).not.toMatch(/DEFERRED|undefined/);
}, 60_000);

test("the first page says so when nothing is left, and keeps focus on the list", async () => {
  const { page } = h;
  await worklist([[{ request_id: "only", assignment: "AVAILABLE" }]]);
  await button(t("cases.claim")).press("Enter");
  await expect(page.getByText(t("cases.noneWaiting"))).toBeVisible();
  await expect(heading()).toBeFocused();
}, 60_000);

const event = (id: string, category: "FEATURE" | "SUPPORT", more: Partial<RequestEvent> = {}): RequestEvent => ({
  id, request_id: id, category, action: "OPEN", vendor: false, message: `About ${id}`, revision: 1, created_at: now, redacted: false,
  ...(category === "FEATURE" ? { disposition: null, last_disposition: null } : {}), ...more,
});

/** Staff conversations for one customer, reached through its request list. */
async function conversations(events: RequestEvent[], write: (body: RequestEvent & { expected_revision: number }) => void = () => {}) {
  const { page } = h;
  await worklist([[{ request_id: events[0]!.request_id, assignment: "AVAILABLE" }]]);
  await page.route(url => url.pathname === "/api/platform/requests", route => {
    const request = route.request();
    if (request.method() === "DELETE") return route.fulfill({ status: 429, json: { error: { code: "too_many_requests", message: "refused" } } });
    if (request.method() === "POST") {
      write(request.postDataJSON());
      return route.fulfill({ json: events[0] });
    }
    const thread = new URL(request.url()).searchParams.get("request_id");
    return route.fulfill({ json: { items: events.filter(e => !thread || e.request_id === thread), before: null } });
  });
  await button(t("cases.view")).click();
}
const openFromList = async (id: string) => {
  await button(t("cases.list")).click();
  await h.page.getByRole("article").filter({ hasText: `About ${id}` }).getByRole("button", { name: t("cases.view") }).click();
  await expect(h.page.locator("bdi", { hasText: id })).toBeVisible();
};

test("opening another request starts clean of the last one's removal and decision", async () => {
  const { page } = h;
  await page.route("**/api/v1/auth/passkey/login/start", route => route.fulfill({
    json: { ceremony_id: "ceremony", challenge: { publicKey: { challenge: "c2lnbg", allowCredentials: [] } }, expires_at: "2999-01-01T00:00:00Z" },
  }));
  await conversations([event("one", "FEATURE"), event("two", "FEATURE")]);
  await page.getByLabel(t("cases.action")).selectOption("RESOLVE");
  await button(t("cases.redact")).click();
  await page.getByLabel(t("cases.redactReason")).selectOption("SHARED_IN_ERROR");
  await page.getByRole("button", { name: t("composer.verb.remove") }).click();
  await expect(page.getByRole("alert")).toBeVisible();
  await button(t("cases.keep")).click();
  await openFromList("two");
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(page.getByLabel(t("cases.action"))).toHaveValue("REPLY");
  await expect(page.getByLabel(t("cases.decision"))).toHaveValue("");
  await button(t("cases.redact")).click();
  await expect(page.getByLabel(t("cases.redactReason"))).toHaveValue("");
}, 60_000);

test("staff can move a resolved feature request from planned to delivered, and the requester sees it", async () => {
  const { page } = h;
  const planned = event("planned", "FEATURE", { action: "RESOLVE", vendor: true, revision: 2, disposition: "PLANNED", last_disposition: "PLANNED" });
  const events = [planned, event("answered", "SUPPORT", { action: "RESOLVE", vendor: true, revision: 2 })];
  const writes: unknown[] = [];
  await conversations(events, body => {
    writes.push(body);
    events[0] = event(body.id, "FEATURE", { ...body, revision: 3, vendor: true, last_disposition: body.disposition });
  });
  const send = button(t("cases.reply"));
  await page.getByLabel(t("cases.message")).fill("It is available now.");
  // The conversation is closed: without a decision there is nothing to add to it.
  await expect(send).toHaveAttribute("aria-disabled", "true");
  await expect(page.getByLabel(t("cases.action"))).toHaveCount(0);
  await page.getByLabel(t("cases.decision")).selectOption("DELIVERED");
  await send.click();
  await expect(page.getByText(t("cases.recordedDecision", { decision: t("cases.delivered") }))).toBeVisible();
  expect(writes).toMatchObject([{ request_id: "planned", expected_revision: 2, action: "RESOLVE", disposition: "DELIVERED", message: "It is available now." }]);

  await openFromList("answered");
  await expect(page.getByLabel(t("cases.message"))).toHaveCount(0);
  await expect(page.getByLabel(t("cases.decision"))).toHaveCount(0);

  await page.route(url => url.pathname === "/api/v1/tenant/platform-requests", route => route.fulfill({ json: { items: [events[0]], before: null } }));
  await openBrowserTestPage(page, h.url, page.locator("#account"));
  await page.locator("#account").click();
  await button(t("cases.title")).click();
  await expect(page.getByText(t("cases.recordedDecision", { decision: t("cases.delivered") }))).toBeVisible();
}, 60_000);
