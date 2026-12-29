// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { chromium, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";
import { pickerTestServer } from "../../../ui/server-picker/browser-test";

let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
let url: string;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await pickerTestServer("period-unlock", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { RouterProvider, createMemoryHistory, createRootRoute, createRouter } from '@tanstack/react-router';
    import { configure } from '@console/api';
    import { webPlatform } from '@console/api/web';
    import { loadCatalog } from '@console/i18n';
    import { UnlockDialog } from '/apps/web/src/features/periods/ui/unlock-dialog.tsx';
    import '/apps/web/src/app.css';
    configure(webPlatform);
    await loadCatalog('ko');
    const lock = { id: 'lock-1', domain: 'ATTENDANCE', periodStart: '2026-12-01', periodEnd: '2026-12-31', active: true };
    const router = createRouter({ history: createMemoryHistory(), routeTree: createRootRoute({
      component: () => h(UnlockDialog, { lock, lateDays: true, onClose: () => {}, onDone: () => {} }) }) });
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router })));
  `);
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  url = `http://localhost:${(server.httpServer!.address() as { port: number }).port}/period-unlock`;
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("an unlock refused because the account belongs to no person offers the link in the same dialog", async () => {
  let code = "second_person_required";
  let linked = false;
  // A person takes their time over a passkey: an instant one hides where the focus goes meanwhile.
  await page.addInitScript(() => Object.defineProperty(navigator.credentials, "get", {
    configurable: true,
    value: () => new Promise(done => setTimeout(() => done({ toJSON: () => ({ id: "credential" }) }), 400)),
  }));
  await page.route("**/api/v1/**", route => {
    const { pathname } = new URL(route.request().url());
    const post = route.request().method() === "POST";
    if (pathname === "/api/v1/auth/passkey/step-up/start") {
      const { binding } = route.request().postDataJSON() as { binding: unknown };
      return route.fulfill({ json: { ceremony_id: "ceremony", challenge: { publicKey: { challenge: "Y2hhbGxlbmdl" } }, expires_at: "2099-01-01T00:00:00Z", binding } });
    }
    if (pathname === "/api/v1/users/me/own-record/prepare") return route.fulfill({ json: { action_kind: "EXCEPTION_DECIDE", object_id: "account-1", reason_key: "passkey_step_up_exception_decide", replay_attempt: null, payload_hash: "a".repeat(64) } });
    if (pathname === "/api/v1/users/me/own-record") {
      if (!post) return route.fulfill({ json: { offered: true } });
      linked = true;
      return route.fulfill({ status: 201, json: { employee_id: "employee-1", attestation_id: "attestation-1" } });
    }
    if (post) return route.fulfill({ status: 403, json: { error: { code, message: "refused" } } });
    if (pathname === "/api/v1/users/me") return route.fulfill({ json: { id: "account-1", display_name: "Avery Synthetic", employee_id: linked ? "employee-1" : null } });
    if (pathname === "/api/v1/employees") return route.fulfill({ json: { items: [], total: 13, offset: 0, limit: 1, next_cursor: null } });
    if (pathname === "/api/v1/reason-codes") return route.fulfill({ json: { items: [{ code: "RETRO_CORRECTION", label: "Correction", requires_note: false, active: true }] } });
    return route.fulfill({ status: 404, json: { error: { code: "not_found", message: "not found" } } });
  });
  const dialog = page.getByRole("dialog");
  const unlock = dialog.getByRole("button", { name: t("periodLocks.unlock.commit"), exact: true });
  const find = dialog.getByRole("link", { name: t("people.linkMine.find"), exact: true });
  await openBrowserTestPage(page, url, unlock);
  await unlock.click();
  await expect(dialog.getByRole("alert")).toBeVisible();
  await expect(find).toHaveCount(0);
  code = "period_unlock.refuse.identity_unbound";
  await unlock.click();
  await expect(find).toBeVisible();
  await expect(dialog.getByRole("alert")).toContainText(t("periodLocks.unlock.unlinked"));
  await dialog.getByRole("textbox", { name: t("people.linkMine.name") }).fill("Avery Synthetic");
  await dialog.getByRole("button", { name: t("uiOverrideSheet.stepUp", { action: t("people.linkMine.create") }), exact: true }).press("Enter");
  await expect(find).toHaveCount(0);
  await expect(unlock).toBeFocused();
}, 60_000);
