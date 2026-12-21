// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import catalog from "@console/i18n/tenant-reference";
import { openBrowserTestPage, selectTrigger, startHarness } from "../../../lib/browser-test";
import type { RequestEvent } from "../api";

const CODE = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
import { configure, session } from '@console/api';
import { i18n, loadCatalog } from '@console/i18n';
import { ConsoleAccountMenu } from '/apps/web/src/shell/console/console-account-menu.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
const claims = { sub: 'sender', org: 'tenant', platform: location.search.includes('operator'), roles: [], read_only: false };
session.set({ access_token: 'local.' + btoa(JSON.stringify(claims)) + '.test', privacy_consent_accepted: true });
i18n.set(location.search.includes('english') ? 'en' : 'ko');
await loadCatalog();
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ['/'] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client },
  e(RouterContextProvider, { router }, e(ConsoleAccountMenu, { id: 'account', name: 'Morgan' }))));
`;

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("platform-requests", CODE);
  h.page.setDefaultTimeout(9000);
}, 60_000);
afterAll(async () => { await h?.close(); });

test.each(["ko", "en"] as const)("a tenant can find transfer guidance without public Docs and open a private request in %s", async locale => {
  await loadCatalog(locale);
  i18n.set(locale);
  const suffix = locale === "en" ? "?english" : "";
  const guide = t("cases.guide"), ask = t("cases.title"), create = t("cases.create");
  const topic = catalog.guides.find(([key]) => key === "department-attendance")!;
  const [title, , text] = topic[locale === "ko" ? 2 : 3] as [string, string, string];
  const query = locale === "en" ? "transfer" : title.split(" ")[1]!;
  const { page } = h;
  const reads: string[] = [];
  await page.setViewportSize({ width: 390, height: 844 });
  const service = (url: URL) => url.pathname.startsWith("/api/");
  await page.route(service, route => {
    reads.push(route.request().method() + " " + route.request().url());
    return route.fulfill({ json: { items: [], before: null } });
  });
  try {
    await openBrowserTestPage(page, h.url + suffix, page.locator("#account"));
    await page.locator("#account").click();
    await page.getByRole("button", { name: guide }).click();
    const search = page.getByRole("searchbox");
    await expect(search).toBeVisible();
    await search.fill("no-match-913");
    await expect(page.getByRole("button", { name: title })).toHaveCount(0);
    await search.fill(query.normalize("NFD"));
    await page.getByRole("button", { name: title }).click();
    await expect(page.getByText(text, { exact: false })).toBeVisible();
    expect(reads).toEqual([]);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    await page.getByRole("button", { name: ask }).click();
    await expect(page.getByRole("button", { name: create })).toBeVisible();
    expect(reads.length).toBeGreaterThan(0);
    for (const read of reads) {
      expect(read).toMatch(/^GET /);
      expect(decodeURIComponent(read).normalize()).not.toContain(query);
    }
  } finally {
    i18n.set("ko");
    await page.unroute(service);
  }
}, 45_000);

const now = "2026-12-21T00:00:00Z";
test("a tenant can recover an accepted feature request and must review a concurrent reply", async () => {
  const { page } = h;
  await page.setViewportSize({ width: 390, height: 844 });
  const events: RequestEvent[] = [];
  const writes: string[] = [];
  await page.route(url => url.pathname === "/api/v1/tenant/platform-requests", async route => {
    const req = route.request();
    if (req.method() === "GET") return route.fulfill({ json: { items: events, before: null } });
    const body = req.postDataJSON();
    writes.push(req.headers()["idempotency-key"]!);
    events.unshift({ ...body, revision: body.expected_revision + 1, created_at: now, vendor: false });
    if (body.action === "OPEN") return route.abort("failed");
    return route.fulfill({ json: events[0] });
  });
  await openBrowserTestPage(page, h.url, page.locator("#account"));
  await page.locator("#account").click();
  const button = (name: string) => page.getByRole("button", { name });
  await button(t("cases.title")).click();
  await button(t("cases.create")).click();
  await page.locator("select").selectOption("FEATURE");
  const message = page.locator("textarea");
  await message.fill("Printable summary");
  await button(t("cases.send")).click();
  await button(t("requestOutcome.check")).click();
  await expect(page.getByText(t("cases.received"))).toBeVisible();
  await expect(page.getByText("Printable summary")).toBeVisible();
  expect(writes).toEqual([events[0]!.id]);
  expect(events[0]).toMatchObject({ category: "FEATURE", action: "OPEN", request_id: writes[0] });
  await message.fill("With page numbers");
  events.unshift({ ...events[0]!, id: "answer", action: "REPLY", message: "Any other details?", revision: 2, vendor: true });
  await button(t("cases.refresh")).click();
  await expect(button(t("cases.reply"))).toBeDisabled();
  await expect(message).toHaveValue("With page numbers");
  await button(t("cases.reviewed")).click();
  await button(t("cases.reply")).click();
  await expect(page.getByText("With page numbers")).toBeVisible();
  expect(events[0]).toMatchObject({ revision: 3, request_id: writes[0], action: "REPLY" });
  expect(writes).toHaveLength(2);
}, 60_000);

test("a platform operator selects a customer before reading or resolving a request", async () => {
  const { page } = h;
  await page.setViewportSize({ width: 1440, height: 900 });
  const org = { id: "customer-id", name: "Customer", slug: "customer", status: "ACTIVE" };
  await page.route("**/api/platform/orgs", route => route.fulfill({ json: [org] }));
  await page.route("**/api/platform/requests/waiting*", route => route.fulfill({ json: { items: [], after: null } }));
  const targets: (string | null)[] = [];
  let event: RequestEvent = {
    id: "initial", request_id: "initial", category: "SUPPORT", action: "OPEN", vendor: false,
    message: "How to reset?", revision: 1, created_at: now,
  };
  await page.route(url => url.pathname === "/api/platform/requests", route => {
    const req = route.request();
    targets.push(new URL(req.url()).searchParams.get("org_id"));
    if (req.method() === "GET") return route.fulfill({ json: { items: [event], before: null } });
    const body = req.postDataJSON();
    event = { ...body, revision: body.expected_revision + 1, vendor: true, created_at: now };
    return route.fulfill({ json: event });
  });
  await openBrowserTestPage(page, h.url + "?operator", page.locator("#account"));
  await page.locator("#account").click();
  await page.getByRole("button", { name: t("cases.queue") }).click();
  await selectTrigger(page, t("tenants.support.selectOrg")).click();
  expect(targets).toHaveLength(0);
  await page.getByRole("option", { name: "Customer (customer)" }).click();
  await page.getByRole("button", { name: t("cases.view") }).click();
  await page.locator("select").selectOption("RESOLVE");
  await page.locator("textarea").fill("Open account settings.");
  await page.getByRole("button", { name: t("cases.resolve") }).click();
  await expect(page.getByText("Open account settings.")).toBeVisible();
  await expect(page.locator("textarea")).toHaveCount(0);
  expect(event).toMatchObject({ request_id: "initial", action: "RESOLVE", revision: 2 });
  expect(new Set(targets)).toEqual(new Set([org.id]));
}, 60_000);

test("the mobile worklist pages without fetching case content and opens only the chosen receipt", async () => {
  const { page } = h;
  await page.setViewportSize({ width: 390, height: 844 });
  const org = { id: "selected-id", name: "Help customer", slug: "support-one", status: "ACTIVE" };
  await page.route("**/api/platform/orgs", route => route.fulfill({ json: [org] }));
  const targets: string[][] = [];
  let assignment = "AVAILABLE";
  let version = 0;
  const assignments: unknown[] = [];
  const reads: URLSearchParams[] = [];
  await page.route("**/api/platform/requests/waiting*", route => {
    if (route.request().method() === "PUT") {
      const body = route.request().postDataJSON();
      assignments.push(body);
      version += 1;
      if (version === 3) {
        assignment = "TAKEN";
        return route.fulfill({ status: 409, json: { error: { code: "conflict", message: "Refresh" } } });
      }
      assignment = body.claim ? "MINE" : "AVAILABLE";
      return route.fulfill({ json: { position: "27", assignment_version: version, claimed: body.claim } });
    }
    const query = new URL(route.request().url()).searchParams;
    reads.push(query);
    if (query.get("min_wait_minutes") === "1440" || query.get("assignment") === "MINE") {
      return route.fulfill({ json: { items: [], after: null } });
    }
    const next = query.get("after") === "26";
    return route.fulfill({ json: {
      items: [{ org_id: org.id, request_id: next ? "next-receipt" : "first-receipt", waiting_since: now,
        ...(next ? { assignment, assignment_version: version, position: "27", wait_minutes: 307 } : {}) }],
      after: next ? null : "26",
    } });
  });
  await page.route(url => url.pathname === "/api/platform/requests", route => {
    const params = new URL(route.request().url()).searchParams;
    targets.push([params.get("org_id") ?? "", params.get("request_id") ?? ""]);
    return route.fulfill({ json: { items: [{
      id: "next-receipt", request_id: "next-receipt", category: "FEATURE", action: "OPEN", vendor: false,
      message: "A private feature request", revision: 1, created_at: now,
    }], before: null } });
  });
  await openBrowserTestPage(page, h.url + "?operator", page.locator("#account"));
  await page.locator("#account").click();
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button(t("cases.queue")).click();
  await expect(page.getByText("first-receipt")).toBeVisible();
  await expect(button(t("cases.claim"))).toHaveCount(0);
  const owner = page.getByLabel(t("cases.ownership"), { exact: true });
  const age = page.getByLabel(t("cases.minWait"), { exact: true });
  await owner.selectOption("MINE");
  await expect(page.getByText(t("cases.noMatches"))).toBeVisible();
  await button(t("cases.clearFilters")).click();
  await expect(page.getByText("first-receipt")).toBeVisible();
  await age.selectOption("240");
  await expect.poll(() => reads.at(-1)?.get("min_wait_minutes")).toBe("240");
  await button(t("cases.next")).click();
  await expect(page.getByText("next-receipt")).toBeVisible();
  await expect(page.getByText(t("cases.elapsed", { hours: "5", minutes: "7" }))).toBeVisible();
  expect(reads.at(-1)?.get("min_wait_minutes")).toBe("240");
  await button(t("cases.claim")).click();
  await expect(page.getByRole("article").getByText(t("cases.handling"))).toBeVisible();
  await button(t("cases.release")).click();
  await expect(page.getByRole("article").getByText(t("cases.available"))).toBeVisible();
  const target = { org_id: org.id, request_id: "next-receipt", position: "27" };
  expect(assignments).toEqual([
    { ...target, expected_version: 0, claim: true },
    { ...target, expected_version: 1, claim: false },
  ]);
  await button(t("cases.claim")).click();
  await expect(page.getByText(t("cases.taken"))).toBeVisible();
  await expect(button(t("cases.claim"))).toHaveCount(0);
  await expect(button(t("cases.release"))).toHaveCount(0);
  await expect(page.getByText("A private feature request")).toHaveCount(0);
  expect(targets).toHaveLength(0);
  await button(t("cases.view")).click();
  await expect(page.getByText("A private feature request")).toBeVisible();
  expect(targets).toEqual([[org.id, "next-receipt"]]);
  await page.locator("textarea").fill("Editing");
  await expect(button(t("cases.waiting"))).toBeDisabled();
  await page.locator("textarea").fill("");
  await button(t("cases.waiting")).click();
  await expect(page.getByText("next-receipt")).toBeVisible();
  await expect(button(t("cases.view"))).toBeFocused();
  await expect(age).toHaveValue("240");
  expect(reads.at(-1)?.get("after")).toBe("26");
  await age.selectOption("1440");
  await expect(page.getByText(t("cases.noMatches"))).toBeVisible();
  expect(reads.at(-1)?.has("after")).toBe(false);
  await expect(button(t("cases.previous"))).toHaveCount(0);
  await button(t("cases.clearFilters")).click();
  await expect(page.getByText("first-receipt")).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});

test("a lost claim can be confirmed even after it leaves a filtered page", async () => {
  const { page } = h;
  const org = { id: "claim-org", name: "Example", slug: "example", status: "ACTIVE" };
  const position = "9007199254740997";
  let claims = 0;
  let verified = false;
  await page.route("**/api/platform/orgs", route => route.fulfill({ json: [org] }));
  await page.route("**/api/platform/requests/waiting*", route => {
    if (route.request().method() === "PUT") {
      claims++;
      return route.abort("failed");
    }
    const query = new URL(route.request().url()).searchParams;
    if (query.get("after") === "9007199254740996" && !query.has("assignment")) verified = true;
    const visible = !claims || (verified && !query.has("assignment"));
    const item = { org_id: org.id, request_id: "claim-request", position, waiting_since: now, wait_minutes: 10,
      assignment: claims ? "MINE" : "AVAILABLE", assignment_version: claims };
    return route.fulfill({ json: { items: visible ? [item] : [], after: null } });
  });
  await openBrowserTestPage(page, h.url + "?operator", page.locator("#account"));
  await page.locator("#account").click();
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button(t("cases.queue")).click();
  await page.getByLabel(t("cases.ownership"), { exact: true }).selectOption("AVAILABLE");
  await button(t("cases.claim")).click();
  await button(t("requestOutcome.check")).click();
  await expect(page.getByText(t("cases.noMatches"))).toBeVisible();
  expect(verified).toBe(true);
  expect(claims).toBe(1);
  await button(t("cases.clearFilters")).click();
  await expect(page.getByRole("article").getByText(t("cases.handling"))).toBeVisible();
});
