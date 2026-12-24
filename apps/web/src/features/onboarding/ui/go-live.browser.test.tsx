// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

const facts = {
  entities: 1, workplaces: 1, staffed_workplaces_without_registration: 0, empty_workplaces_without_registration: 0, org_units: 1, employees: 2,
  employees_starting_later: 0, setup_writes: 3, prepared_grants: 0, grants_effective_in_setup: 0, hr_accounts_invited: 1, hr_accounts_enrolled: 1,
};
const preview = (phase: "SETUP" | "OPERATING") => ({
  phase, digest: phase, line_digests: {}, facts, blockers: [], warnings: [], becomes_governed: ["setup_undo_becomes_correction"], roles_becoming_active: [],
  access_admin_holders: [], hr_accounts_with_no_grant: [], breakdown: [{ kind: "legal_entity", id: "00000000-0000-4000-8000-000000000001", name: "Hangang", employees: 2, org_units: 1 }],
});
const receipt = { go_live_at: "2026-12-24T09:00:00Z", go_live_by: "00000000-0000-4000-8000-000000000002", preview_digest: "a", facts_snapshot_version: 1, facts_snapshot: facts };

let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "go-live-browser-test",
    viewport: { width: 1280, height: 800 },
    readySelector: "body[data-ready]",
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
      import { configure } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import { useQuery } from '@tanstack/react-query';
      import { modulesQuery } from '/apps/web/src/features/onboarding/api.ts';
      import { bindAnnouncer } from '/apps/web/src/lib/react/announce.ts';
      import { GoLive } from '/apps/web/src/features/onboarding/ui/go-live.tsx';
      const asked = window.asked = [], waiting = {};
      const spoken = window.spoken = [];
      bindAnnouncer(message => { spoken.push(message); });
      const Menu = () => { useQuery(modulesQuery); return null; };
      // An answer comes when the test gives it: answer(path, body, status).
      window.answer = (path, body, status = 200) => waiting[path].shift()(new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } }));
      window.waiting = path => waiting[path]?.length ?? 0;
      window.fetch = (input, init) => { const r = new Request(input, init), path = new URL(r.url).pathname.replace('/api/v1/', ''); asked.push(path); return new Promise(resolve => (waiting[path] ??= []).push(resolve)); };
      await loadCatalog('ko');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => ({ id: 'test', type: 'public-key' }), create: async () => null } });
      let root;
      window.openGoLive = retry => {
        root?.unmount(); asked.length = spoken.length = 0; for (const k in waiting) delete waiting[k];
        const router = window.router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ['/setup/go-live'] }) });
        const client = new QueryClient({ defaultOptions: { queries: { retry, retryDelay: 0 } } });
        root = createRoot(document.getElementById('root'));
        root.render(h(QueryClientProvider, { client }, h(RouterContextProvider, { router }, h(Menu), h(GoLive))));
      };
      document.body.dataset.ready = '';
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

type Handles = { asked: string[]; spoken: string[]; waiting: (path: string) => number; answer: (path: string, body: unknown, status?: number) => void; openGoLive: (retry: number) => void; router: { history: { location: { pathname: string } }; navigate: (to: { href: string }) => Promise<void> } };
const PREVIEW = "onboarding/go-live/preview", RECEIPT = "onboarding/go-live/receipt", MENU = "onboarding/modules";
const answer = async (path: string, body: unknown, status = 200) => {
  await expect.poll(() => mounted.page.evaluate(p => (window as unknown as Handles).waiting(p as string), path)).toBeGreaterThan(0);
  await mounted.page.evaluate(([p, b, s]) => (window as unknown as Handles).answer(p as string, b, s as number), [path, body, status] as const);
};
const times = (path: string) => mounted.page.evaluate(p => (window as unknown as Handles).asked.filter(a => a === p).length, path);
const open = async (retry = 0) => {
  await mounted.page.evaluate(n => (window as unknown as Handles).openGoLive(n), retry);
  await answer(MENU, []);
};
const path = () => mounted.page.evaluate(() => (window as unknown as Handles).router.history.location.pathname);
const picture = () => mounted.page.evaluate(() => [...document.querySelectorAll("section, h1, h2, a, button")].map(e => {
  const r = e.getBoundingClientRect();
  return `${e.tagName} ${e.textContent} ${Math.round(r.top)}+${Math.round(r.height)}`;
}));
const start = () => mounted.page.getByRole("button", { name: t("setup.golive.start"), exact: true });
const press = async () => {
  await start().click();
  await answer("auth/passkey/login/start", { ceremony_id: "00000000-0000-4000-8000-000000000003", expires_at: "2099-01-01T00:00:00Z", challenge: { publicKey: { challenge: "AQID", rpId: "localhost" } } });
};

test("from the start until Home the page stays as it was confirmed, and says that it started", async () => {
  await open();
  await answer(PREVIEW, preview("SETUP"));
  await element(start()).toBeEnabled();
  const before = await picture();
  await press();
  await answer("onboarding/go-live", { phase: "OPERATING", go_live_at: receipt.go_live_at, notified: 1 });
  // Home waits for the menu's reads. However long they take, the start is said at once and the way back stays open.
  const done = t("setup.golive.done", { at: fmtDateTime(receipt.go_live_at) });
  await element(mounted.page.getByText(done, { exact: true })).toBeVisible();
  expect(await mounted.page.evaluate(() => (window as unknown as Handles).spoken)).toEqual([done]);
  await element(mounted.page.getByRole("link", { name: t("common.back"), exact: true })).toHaveAttribute("href", "/");
  await element(start()).toBeDisabled();
  expect(await picture()).toEqual(before);
  await answer(MENU, []);
  await answer(MENU, []);
  await expect.poll(path).toBe("/");
  // Until Home is drawn nothing changes under the pointer, and the start cannot be pressed a second time.
  await element(start()).toBeDisabled();
  expect(await picture()).toEqual(before);
  expect(await times(PREVIEW)).toBe(1);
  expect(await times(RECEIPT)).toBe(0);
}, 30_000);

test("once it started, the only administrator's confirmation can no longer be taken back", async () => {
  await open();
  await answer(PREVIEW, { ...preview("SETUP"), warnings: [{ code: "sole_holder", count: 1, remedy: null, records: [], total: 0 }] });
  const box = mounted.page.getByRole("checkbox", { name: t("setup.golive.soleHolder"), exact: true });
  await box.check();
  await press();
  await answer("onboarding/go-live", { phase: "OPERATING", go_live_at: receipt.go_live_at, notified: 1 });
  await element(mounted.page.getByText(t("setup.golive.done", { at: fmtDateTime(receipt.go_live_at) }))).toBeVisible();
  await element(box).toBeDisabled();
  await element(box).toBeChecked();
}, 30_000);

test("menu reads that fail after the start do not keep the person from Home", async () => {
  await open();
  await answer(PREVIEW, preview("SETUP"));
  await press();
  await answer("onboarding/go-live", { phase: "OPERATING", go_live_at: receipt.go_live_at, notified: 1 });
  const down = { error: { code: "service_unavailable", message: "down" } };
  await answer(MENU, down, 503);
  await answer(MENU, down, 503);
  await expect.poll(path).toBe("/");
}, 30_000);

test("a person who moved on while it started is not taken Home: the page reads what it is now", async () => {
  await open();
  await answer(PREVIEW, preview("SETUP"));
  await press();
  await mounted.page.evaluate(() => (window as unknown as Handles).router.navigate({ href: "/setup/go-live?tab=receipt" }));
  await answer("onboarding/go-live", { phase: "OPERATING", go_live_at: receipt.go_live_at, notified: 1 });
  await answer(MENU, []);
  await answer(MENU, []);
  await expect.poll(() => times(PREVIEW)).toBe(2);
  await answer(PREVIEW, preview("OPERATING"));
  await answer(RECEIPT, receipt);
  await element(mounted.page.getByRole("heading", { name: t("setup.receipt.recorded"), exact: true })).toBeVisible();
  await element(start()).toHaveCount(0);
}, 30_000);

test("a refused start reads the preview again", async () => {
  await open();
  await answer(PREVIEW, preview("SETUP"));
  await press();
  await answer("onboarding/go-live", { error: { code: "preview_stale", message: "changed" } }, 409);
  await expect.poll(() => times(PREVIEW)).toBe(2);
  await answer(PREVIEW, preview("SETUP"));
  await element(start()).toBeEnabled();
}, 30_000);

test("the receipt page opens with its receipt, so nothing under it moves", async () => {
  await open();
  await answer(PREVIEW, preview("OPERATING"));
  const now = mounted.page.getByRole("heading", { name: t("setup.receipt.liveDetails"), exact: true });
  await expect.poll(() => times(RECEIPT)).toBe(1);
  await element(now).toHaveCount(0);
  await answer(RECEIPT, receipt);
  await element(mounted.page.getByRole("heading", { name: t("setup.receipt.recorded"), exact: true })).toBeVisible();
  await element(now).toBeVisible();
}, 30_000);

test("a first receipt read that fails is asked again before the page opens; one that keeps failing says so there", async () => {
  const now = mounted.page.getByRole("heading", { name: t("setup.receipt.liveDetails"), exact: true });
  const down = { error: { code: "service_unavailable", message: "down" } };
  for (const last of [receipt, undefined]) {
    await open(1);
    await answer(PREVIEW, preview("OPERATING"));
    await answer(RECEIPT, down, 503);
    await expect.poll(() => times(RECEIPT)).toBe(2);
    await element(now).toHaveCount(0);
    await (last ? answer(RECEIPT, last) : answer(RECEIPT, down, 503));
    await element(now).toBeVisible();
    await element(mounted.page.getByRole("heading", { name: t("setup.receipt.recorded"), exact: true })).toHaveCount(last ? 1 : 0);
    await element(mounted.page.getByRole("button", { name: t("common.retry"), exact: true })).toHaveCount(last ? 0 : 1);
  }
}, 30_000);
