// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, selectTrigger, startHarness } from "../../../lib/browser-test";
import type { RequestEvent } from "../api";
import { requestsHarness } from "./requests.browser-fixture";

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("request-redaction", requestsHarness);
  h.page.setDefaultTimeout(9000);
}, 60_000);
afterAll(async () => { await h?.close(); });

const now = "2026-12-21T00:00:00Z";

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
