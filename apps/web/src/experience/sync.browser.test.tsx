// SPDX-License-Identifier: LicenseRef-Proprietary
import { dirname, resolve } from "node:path";
import { readFileSync, realpathSync } from "node:fs";
import { afterAll, beforeAll, beforeEach, test } from "vitest";
import { expect } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage, type Browser, type Page } from "../lib/browser-test";
import { EXPERIENCE_SOURCE_KEY } from "./store";
import { EXPERIENCE_KEY } from "../lib/prefs";

const PREFS_JS = readFileSync(new URL("../../public/prefs.js", import.meta.url), "utf8");

let server: ViteDevServer;
let browser: Browser;
let page: Page;
let resetStorageOnBoot = true;
let device: Record<string, string> = {};
let workspace: Record<string, unknown> = { layout: {} };
let tenantStyle = "console";
let writes: string[] = [];

beforeAll(async () => {
  server = await createServer({
    configFile: false, cacheDir: ".cache/experience-sync-test", logLevel: "error",
    define: { "process.env.VIRT_ON": "true" }, optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), dirname(realpathSync("node_modules/pretendard"))] } },
    plugins: [{ name: "experience-sync-test", resolveId: id => id === "/experience-sync-test.js" ? "\0experience-sync-test" : undefined,
      load: id => id === "\0experience-sync-test" ? `
        import React, { useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider, useQuery } from '@tanstack/react-query';
        import { configure, session } from '@console/api';
        import { webPlatform } from '@console/api/web';
        import { useExperienceSync, workspaceQuery } from '/apps/web/src/experience/store.ts';
        import { settingsQuery } from '/apps/web/src/reference/settings/api.ts';
        import '/apps/web/src/app.css';

        configure({ ...webPlatform, passkeys: { get: async () => null, create: async () => null } });
        session.set({
          access_token: 'h.' + btoa(JSON.stringify({ sub: 'user-1', org: 'org-1', name: 'Test User' })) + '.s',
          token_type: 'Bearer',
          refresh_expires_at: '2099-01-01T00:00:00Z',
          requires_passkey_setup: false,
          privacy_consent_accepted: true,
        });

        function Harness() {
          useExperienceSync(true);
          const reads = [useQuery(workspaceQuery), useQuery(settingsQuery)];
          const settled = reads.every(read => read.isSuccess);
          const [note, setNote] = useState('');
          const [sheet, setSheet] = useState(false);
          const [draft, setDraft] = useState('');
          return React.createElement(React.Fragment, null,
            React.createElement('main', null,
              React.createElement('h1', null, 'Experience Harness'),
              settled ? React.createElement('p', null, 'Reads settled') : null,
              React.createElement('form', { onSubmit: e => e.preventDefault() },
                React.createElement('label', { htmlFor: 'page-note' }, 'Page note'),
                React.createElement('input', { id: 'page-note', value: note, onChange: e => setNote(e.target.value) }),
              ),
              React.createElement('button', { type: 'button', onClick: () => setSheet(true) }, 'Open sheet'),
            ),
            // Outside <main>, as a sheet layer is, so only the sheet rule can find its input.
            // Escape closes it while its input still has focus; Firefox then fires no change, so only the sheet leaving says so.
            sheet ? React.createElement('div', { role: 'dialog', 'aria-label': 'Sheet', onKeyDown: e => { if (e.key === 'Escape') { setDraft(''); setSheet(false); } } },
              React.createElement('label', { htmlFor: 'sheet-input' }, 'Sheet input'),
              React.createElement('input', { id: 'sheet-input', value: draft, onChange: e => setDraft(e.target.value) }),
            ) : null,
          );
        }

        const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: 60_000 } } });
        window.rereadWorkspace = () => client.invalidateQueries(workspaceQuery);
        createRoot(document.getElementById('root')).render(
          React.createElement(QueryClientProvider, { client }, React.createElement(Harness))
        );
      ` : undefined }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage();
  await page.route("**/prefs.js", route => {
    // Start each case on its own device seed. Reloads within the same case keep what the page stored.
    const seed = resetStorageOnBoot
      ? `localStorage.clear(); sessionStorage.clear(); for (const [k, v] of Object.entries(${JSON.stringify(device)})) localStorage.setItem(k, v);`
      : "";
    resetStorageOnBoot = false;
    return route.fulfill({
      contentType: "application/javascript",
      body: `${seed}\n${PREFS_JS}\nwindow.experienceAtBoot = document.documentElement.dataset.experience ?? null;`,
    });
  });
  await page.route("**/experience-sync-test", route => route.fulfill({
    contentType: "text/html",
    body: '<html lang="ko"><head><title>Experience</title><script src="/prefs.js"></script></head><body><div id="root"></div><script type="module" src="/experience-sync-test.js"></script></body></html>',
  }));
  await page.route("**/api/v1/me/workspace", route => {
    if (route.request().method() !== "GET") writes.push(`${route.request().method()} /api/v1/me/workspace`);
    return route.fulfill({ status: 200, json: workspace });
  });
  await page.route("**/api/v1/settings", route => route.fulfill({
    status: 200,
    json: {
      can_change: true,
      items: [{
        key: "display.experience",
        kind: { type: "code", allowed: ["baseline", "console", "warm-clear"] },
        default: "console",
        value: tenantStyle,
        looser_when: "neutral",
        governance: "tenant",
        legal_basis: null,
        version: tenantStyle === "console" ? "code_default" : "1",
        effective_from: null,
        source: { layer: tenantStyle === "console" ? "code_default" : "tenant", scope_entity_id: null },
        chain: [],
        scheduled: [],
      }],
    },
  }));
}, 60_000);

beforeEach(() => { resetStorageOnBoot = true; writes = []; });
afterAll(async () => { await page?.close(); await browser?.close(); await server?.close(); });

const atBoot = () => page.evaluate(() => (window as Window & { experienceAtBoot?: string | null }).experienceAtBoot);
// Once both reads have answered and two frames have passed, no later step of the sync can still switch the style.
async function settledStyle() {
  await expect(page.getByText("Reads settled", { exact: true })).toBeVisible();
  return page.evaluate(() => new Promise<string | undefined>(done => requestAnimationFrame(() => requestAnimationFrame(() => done(document.documentElement.dataset.experience)))));
}

// Each case: where the Classic choice is stored, the device seed, the workspace layout, the organization's setting,
// and what the device holds once the shell has synced (the style key, then its source).
const storedClassic = [
  ["on the device", { [EXPERIENCE_KEY]: "baseline", [EXPERIENCE_SOURCE_KEY]: "personal" }, {}, "console", ["console", "personal"]],
  ["in the workspace", {}, { experience: "baseline" }, "console", ["console", "personal"]],
  ["as the organization's default", {}, { experience: "tenant" }, "baseline", [null, null]],
  ["as the organization's default cached on the device", { [EXPERIENCE_KEY]: "baseline", [EXPERIENCE_SOURCE_KEY]: "tenant" }, {}, "baseline", [null, null]],
] as const;

for (const [where, seed, layout, tenant, synced] of storedClassic) {
  test(`a Classic choice stored ${where} opens Console on the first frame and after the reads, writes nothing to the server and leaves no Classic value on the device`, async () => {
    device = seed;
    workspace = { layout: { tabs: ["/people"], ...layout } };
    tenantStyle = tenant;
    await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}experience-sync-test`, page.getByRole("heading", { name: "Experience Harness" }));
    expect(await atBoot()).toBe("console");
    expect(await settledStyle()).toBe("console");
    await page.reload({ waitUntil: "commit" });
    await expect(page.getByRole("heading", { name: "Experience Harness" })).toBeVisible();
    expect(await atBoot()).toBe("console");
    expect(await settledStyle()).toBe("console");
    expect(writes).toEqual([]);
    // The first sync rewrote the device: a stored Classic value does not outlive it.
    expect(await page.evaluate(keys => keys.map(key => localStorage.getItem(key)), [EXPERIENCE_KEY, EXPERIENCE_SOURCE_KEY])).toEqual(synced);
  });
}

test("the operator's kill switch forces Classic over a stored choice, holds it on reload, and releases it when cleared", async () => {
  device = { [EXPERIENCE_KEY]: "warm-clear", [EXPERIENCE_SOURCE_KEY]: "personal" };
  workspace = { layout: { experience: "warm-clear" }, legacy_kill_switch_enabled: true };
  tenantStyle = "console";
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}experience-sync-test`, page.getByRole("heading", { name: "Experience Harness" }));
  expect(await atBoot()).toBe("warm-clear");
  expect(await settledStyle()).toBe("baseline");
  // The forced style is not a preference: the stored choice stays as it was.
  expect(await page.evaluate(key => localStorage.getItem(key), EXPERIENCE_KEY)).toBe("warm-clear");

  await page.reload({ waitUntil: "commit" });
  await expect(page.getByRole("heading", { name: "Experience Harness" })).toBeVisible();
  expect(await atBoot()).toBe("baseline");
  expect(await settledStyle()).toBe("baseline");

  workspace = { layout: { experience: "warm-clear" }, legacy_kill_switch_enabled: false };
  await page.reload({ waitUntil: "commit" });
  await expect(page.getByRole("heading", { name: "Experience Harness" })).toBeVisible();
  expect(await settledStyle()).toBe("warm-clear");
  expect(await page.evaluate(() => sessionStorage.getItem("console.experience.rollback"))).toBeNull();
  expect(writes).toEqual([]);
});

test("a kill switch read that arrives while the page holds unsaved input waits until the input is cleared", async () => {
  device = {};
  workspace = { layout: {} };
  tenantStyle = "console";
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}experience-sync-test`, page.getByRole("heading", { name: "Experience Harness" }));
  expect(await settledStyle()).toBe("console");
  const note = page.getByLabel("Page note");
  await note.fill("unsaved draft text");

  workspace = { layout: {}, legacy_kill_switch_enabled: true };
  const reread = page.waitForResponse(response => response.url().endsWith("/api/v1/me/workspace"));
  await page.evaluate(() => (window as Window & { rereadWorkspace?: () => Promise<void> }).rereadWorkspace?.());
  await reread;
  expect(await settledStyle()).toBe("console");
  await expect(note).toHaveValue("unsaved draft text");

  await note.fill("");
  await expect(page.locator("html")).toHaveAttribute("data-experience", "baseline");
  expect(writes).toEqual([]);
});

test("a kill switch read that arrives while a sheet holds unsaved input waits until the sheet closes", async () => {
  device = {};
  workspace = { layout: {} };
  tenantStyle = "console";
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}experience-sync-test`, page.getByRole("heading", { name: "Experience Harness" }));
  expect(await settledStyle()).toBe("console");
  await page.getByRole("button", { name: "Open sheet" }).click();
  const draft = page.getByRole("dialog", { name: "Sheet" }).getByLabel("Sheet input");
  await draft.fill("sheet draft");

  workspace = { layout: {}, legacy_kill_switch_enabled: true };
  const reread = page.waitForResponse(response => response.url().endsWith("/api/v1/me/workspace"));
  await page.evaluate(() => (window as Window & { rereadWorkspace?: () => Promise<void> }).rereadWorkspace?.());
  await reread;
  expect(await settledStyle()).toBe("console");
  await expect(draft).toHaveValue("sheet draft");

  // Closing the sheet discards its draft, and the forced style lands.
  await draft.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.locator("html")).toHaveAttribute("data-experience", "baseline");
  expect(writes).toEqual([]);
});
