// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import type { components } from "@console/api/schema";
import { i18n, loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";
import { categoryLabel } from "../present";

const harness = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
import { configure, session } from '@console/api';
import { i18n, loadCatalog } from '@console/i18n';
import { NotificationCenter } from '/apps/web/src/features/notifications/ui/center.tsx';
import { ReferenceList } from '/apps/web/src/features/home/ui/inbox-finished.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
session.set({ access_token: 'local.' + btoa(JSON.stringify({ sub: 'reader', org: 'tenant', roles: [] })) + '.test', privacy_consent_accepted: true });
i18n.set(location.search.includes('english') ? 'en' : 'ko');
await loadCatalog();
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ['/'] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
const view = location.search.includes('reference') ? ReferenceList : NotificationCenter;
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterContextProvider, { router }, e('main', null, e(view)))));
`;

type Notice = components["schemas"]["NotificationSummary"];
const at = "2026-12-23T00:00:00Z";
const notice = (n: number, category: string, text: string, link: Notice["link"]): Notice => ({
  id: `00000000-0000-4000-8000-00000000000${n}`, recipient_user_id: "reader", category, kind: "info", text, link,
  unread: true, created_at: at, read_at: null, resolved_at: null, muted: false,
});
const support = notice(1, "platform.request.update", "platform_request.updated.v1", { type: "screen", screen: "platform-requests" });
const orgChange = notice(2, "org_change.sole_holder", "org_change.sole_holder.recorded.v1", { type: "object", kind: "org_change", id: "c1" });
// A later server may store templates, categories, kinds and screens this build has never seen.
const future = notice(3, "future_area.alert", "future_area.step2.changed.v3", { type: "screen", screen: "future-area" });
const security: Notice = { ...notice(4, "tenant.ops_recovery", "Recovery requested", { type: "screen", screen: "account" }), can_mute: false };
const notices = [support, orgChange, future, security];
const rawCode = /[a-z0-9]+[._][a-z0-9_]+\.|[a-z]_[a-z]|\.v\d|future-area|platform-requests/;

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await Promise.all([loadCatalog("ko"), loadCatalog("en")]);
  h = await startHarness("notification-center", harness);
  h.page.setDefaultTimeout(9000);
  const answers: Record<string, unknown> = {
    "/api/v1/me/notifications": { items: notices, next_cursor: null },
    "/api/v1/me/notifications/unread-count": { unread: notices.length },
    "/api/v1/me/notifications/summary": { total_unread: notices.length, muted_unread: 0, by_category: notices.map(n => ({ category: n.category, unread: 1 })) },
    "/api/v1/me/notifications/by-object": { items: notices.map(n => ({ link: n.link, total: 1, unread: 1, categories: [n.category], latest: n, muted: false })), next_cursor: null },
    "/api/v1/me/notification-policies": { items: [
      ...notices.map((n, i) => ({ id: `category-${i}`, scope: "category", category: n.category, action: "mute", created_at: at })),
      ...notices.map((n, i) => ({ id: `object-${i}`, scope: "object", link: n.link, action: "mute", created_at: at })),
    ] },
    "/api/v1/me/action-inbox": { items: [], next_cursor: null },
    "/api/v1/me/action-inbox/reference": { items: notices, next_cursor: null },
  };
  await h.page.route(url => url.pathname.startsWith("/api/"), route => {
    return route.fulfill({ json: answers[new URL(route.request().url()).pathname] });
  });
}, 60_000);
afterAll(async () => { i18n.set("ko"); await h?.close(); });

test.each(["ko", "en"] as const)("no list shows a stored template, category or source as a code in %s", async locale => {
  i18n.set(locale);
  const { page } = h;
  const query = locale === "en" ? "english" : "korean";
  const known = [t("notificationCenter.template.platform_request.updated.v1"), t("notificationCenter.template.org_change.sole_holder.recorded.v1")];
  const unknown = t("notificationCenter.template.unknown");

  await openBrowserTestPage(page, `${h.url}?${query}`, page.getByRole("heading", { name: t("notificationCenter.title") }));
  for (const text of [...known, unknown, security.text]) await expect(page.getByText(text, { exact: true }).first()).toBeVisible();
  expect(await page.locator("body").innerText()).not.toMatch(rawCode);

  await page.getByRole("button", { name: t("notificationCenter.sources") }).click();
  const sources = page.getByRole("dialog");
  for (const text of [...known, unknown, security.text]) await expect(sources.getByText(text, { exact: true })).toBeVisible();
  for (const label of [t("cases.title"), t("shellRoutes.orgChanges"), t("opsRecovery.title"), t("notificationCenter.otherCategory")]) {
    await expect(sources.getByText(label, { exact: true })).toBeVisible();
  }
  expect(await sources.innerText()).not.toMatch(rawCode);
  await sources.getByRole("button", { name: t("notificationCenter.close"), exact: true }).last().click();

  await page.getByRole("button", { name: t("notificationCenter.policies") }).click();
  await expect(page.getByRole("dialog").getByRole("listitem")).toHaveCount(notices.length * 2);
  expect(await page.getByRole("dialog").innerText()).not.toMatch(rawCode);

  // The home reference tab lists the same stored notices.
  await openBrowserTestPage(page, `${h.url}?${query}&reference`, page.getByRole("listitem").first());
  for (const text of [...known, unknown, security.text]) await expect(page.getByRole("listitem").filter({ hasText: text })).toBeVisible();
  // Requests open from the account menu, so their notice still leads to the account.
  await expect(page.getByRole("link", { name: known[0]!, exact: true })).toHaveAttribute("href", "/account");
  expect(await page.locator("body").innerText()).not.toMatch(rawCode);
}, 60_000);

test("a notice that always alerts offers no mute of its category or source", async () => {
  i18n.set("ko");
  const { page } = h;
  const settings = async (text: string) => {
    await openBrowserTestPage(page, h.url, page.getByText(text, { exact: true }).first());
    await page.getByText(text, { exact: true }).first().click();
    await page.getByRole("button", { name: t("notificationCenter.policies") }).last().click();
    const dialog = page.getByRole("dialog");
    await expect(dialog.getByRole("button", { name: t("notificationCenter.muteAll") })).toBeVisible();
    return [dialog.getByRole("button", { name: t("notificationCenter.muteSource") }),
      dialog.getByRole("button", { name: t("notificationCenter.muteCategory", { category: categoryLabel(security.category) }) }),
      dialog.getByRole("button", { name: t("notificationCenter.muteCategory", { category: categoryLabel(support.category) }) })];
  };
  for (const button of await settings(security.text)) await expect(button).toHaveCount(0);
  // A server from before the flag sends none: its notices keep both controls.
  const [source, , category] = await settings(t("notificationCenter.template.platform_request.updated.v1"));
  await expect(source!).toBeVisible();
  await expect(category!).toBeVisible();
}, 60_000);
