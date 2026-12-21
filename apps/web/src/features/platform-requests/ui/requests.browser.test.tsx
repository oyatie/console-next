// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, selectTrigger, startHarness } from "../../../lib/browser-test";
import type { RequestEvent } from "../api";

const CODE = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
import { configure, session } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { ConsoleAccountMenu } from '/apps/web/src/shell/console/console-account-menu.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => ({ id: 'staff-key', type: 'public-key' }), create: async () => null } });
const claims = { sub: 'sender', org: 'tenant', platform: location.search.includes('operator'), roles: [], read_only: false };
session.set({ access_token: 'local.' + btoa(JSON.stringify(claims)) + '.test', privacy_consent_accepted: true });
await loadCatalog('ko');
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
    events.unshift({ ...body, revision: body.expected_revision + 1, created_at: now, vendor: false, redacted: false });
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
    message: "How to reset?", revision: 1, created_at: now, redacted: false,
  };
  await page.route(url => url.pathname === "/api/platform/requests", route => {
    const req = route.request();
    targets.push(new URL(req.url()).searchParams.get("org_id"));
    if (req.method() === "GET") return route.fulfill({ json: { items: [event], before: null } });
    const body = req.postDataJSON();
    event = { ...body, revision: body.expected_revision + 1, vendor: true, created_at: now, redacted: false };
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
  await page.route("**/api/platform/requests/waiting*", route => {
    const next = new URL(route.request().url()).searchParams.get("after") === "1.1766275200000000.26";
    return route.fulfill({ json: {
      items: [{ org_id: org.id, request_id: next ? "next-receipt" : "first-receipt", waiting_since: now }],
      after: next ? null : "1.1766275200000000.26",
    } });
  });
  await page.route(url => url.pathname === "/api/platform/requests", route => {
    const params = new URL(route.request().url()).searchParams;
    targets.push([params.get("org_id") ?? "", params.get("request_id") ?? ""]);
    return route.fulfill({ json: { items: [{
      id: "next-receipt", request_id: "next-receipt", category: "FEATURE", action: "OPEN", vendor: false,
      message: "A private feature request", revision: 1, created_at: now, redacted: false,
    }], before: null } });
  });
  await openBrowserTestPage(page, h.url + "?operator", page.locator("#account"));
  await page.locator("#account").click();
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button(t("cases.queue")).click();
  await expect(page.getByText("first-receipt")).toBeVisible();
  await button(t("cases.next")).click();
  await expect(page.getByText("next-receipt")).toBeVisible();
  await expect(page.getByText("A private feature request")).toHaveCount(0);
  expect(targets).toHaveLength(0);
  await button(t("cases.view")).click();
  await expect(page.getByText("A private feature request")).toBeVisible();
  expect(targets).toEqual([[org.id, "next-receipt"]]);
  await page.locator("textarea").fill("Editing");
  await expect(button(t("cases.waiting"))).toBeDisabled();
  await page.locator("textarea").fill("");
  await button(t("cases.waiting")).click();
  await expect(page.getByText("first-receipt")).toBeVisible();
});

test("a requester removes a conversation's text after confirming, and a flood is explained", async () => {
  const { page } = h;
  await page.setViewportSize({ width: 1440, height: 900 });
  const event = (id: string, message: string, revision: number, vendor: boolean): RequestEvent => ({
    id, request_id: "shared", category: "SUPPORT", action: revision === 1 ? "OPEN" : "REPLY", vendor,
    message, revision, created_at: now, redacted: false,
  });
  let events = [event("answer", "We will check.", 2, true), event("shared", "My colleague's ID is in here", 1, false)];
  const removals: (string | null)[] = [];
  await page.route(url => url.pathname === "/api/v1/tenant/platform-requests", route => {
    const req = route.request();
    if (req.method() === "DELETE") {
      removals.push(new URL(req.url()).searchParams.get("request_id"));
      events = events.map(item => ({ ...item, message: "[redacted]", redacted: true }));
      return route.fulfill({ json: { request_id: "shared", redacted: 2 } });
    }
    if (req.method() === "POST") {
      return route.fulfill({ status: 429, json: { error: { code: "too_many_requests", message: "too many new requests today" } } });
    }
    return route.fulfill({ json: { items: events, before: null } });
  });
  await openBrowserTestPage(page, h.url, page.locator("#account"));
  await page.locator("#account").click();
  const button = (name: string) => page.getByRole("button", { name, exact: true });
  await button(t("cases.title")).click();
  await button(t("cases.view")).first().click();
  await expect(page.getByText("My colleague's ID is in here")).toBeVisible();
  await button(t("cases.redact")).click();
  expect(removals).toEqual([]);
  await expect(page.getByText(t("cases.redactConfirm"))).toBeVisible();
  await expect(page.locator("textarea")).toHaveCount(0);
  await button(t("cases.keep")).click();
  await expect(button(t("composer.verb.remove"))).toHaveCount(0);
  await button(t("cases.redact")).click();
  await button(t("composer.verb.remove")).click();
  await expect(page.getByText(t("cases.redacted"))).toHaveCount(2);
  await expect(page.getByText("My colleague's ID is in here")).toHaveCount(0);
  await expect(page.getByText("[redacted]")).toHaveCount(0);
  await expect(button(t("cases.redact"))).toHaveCount(0);
  expect(removals).toEqual(["shared"]);
  await page.locator("textarea").fill("One more question");
  await button(t("cases.reply")).click();
  await expect(page.getByText(t("cases.tooMany"))).toBeVisible();
}, 60_000);

test("staff remove a customer's text only with a reason and a passkey assertion", async () => {
  const { page } = h;
  await page.setViewportSize({ width: 1440, height: 900 });
  const org = { id: "customer-id", name: "Customer", slug: "customer", status: "ACTIVE" };
  await page.route("**/api/platform/orgs", route => route.fulfill({ json: [org] }));
  await page.route("**/api/platform/requests/waiting*", route => route.fulfill({ json: { items: [], after: null } }));
  await page.route("**/api/v1/auth/passkey/login/start", route => route.fulfill({
    json: { ceremony_id: "ceremony", challenge: { publicKey: { challenge: "c2lnbg", allowCredentials: [] } }, expires_at: "2999-01-01T00:00:00Z" },
  }));
  let events: RequestEvent[] = [{
    id: "shared", request_id: "shared", category: "SUPPORT", action: "OPEN", vendor: false,
    message: "Here is my colleague's number", revision: 1, created_at: now, redacted: false,
  }];
  const removals: unknown[] = [];
  await page.route(url => url.pathname === "/api/platform/requests", route => {
    const req = route.request();
    if (req.method() === "DELETE") {
      removals.push(req.postDataJSON());
      events = events.map(item => ({ ...item, message: "[redacted]", redacted: true }));
      return route.fulfill({ json: { request_id: "shared", redacted: 1 } });
    }
    return route.fulfill({ json: { items: events, before: null } });
  });
  await openBrowserTestPage(page, h.url + "?operator", page.locator("#account"));
  await page.locator("#account").click();
  await page.getByRole("button", { name: t("cases.queue") }).click();
  await selectTrigger(page, t("tenants.support.selectOrg")).click();
  await page.getByRole("option", { name: "Customer (customer)" }).click();
  await page.getByRole("button", { name: t("cases.view") }).click();
  await page.getByRole("button", { name: t("cases.redact"), exact: true }).click();
  const commit = page.getByRole("button", { name: t("composer.verb.remove") });
  await expect(commit).toHaveAttribute("aria-disabled", "true");
  await page.locator("select").selectOption("SHARED_IN_ERROR");
  await commit.click();
  await expect(page.getByText(t("cases.redacted"))).toBeVisible();
  expect(removals).toEqual([{ step_up: { ceremony_id: "ceremony", credential: { id: "staff-key", type: "public-key" } }, reason_code: "SHARED_IN_ERROR" }]);
}, 60_000);
