// SPDX-License-Identifier: LicenseRef-Proprietary
import { dirname, resolve } from "node:path";
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/settings-test", logLevel: "error",
    define: { "process.env.VIRT_ON": "true" }, optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), dirname(realpathSync("node_modules/pretendard"))] } },
    plugins: [{ name: "settings-test", resolveId: id => id === "/settings-test.js" ? "\0settings-test" : undefined,
      load: id => id === "\0settings-test" ? `
        import React from 'react'; import {createRoot} from 'react-dom/client';
        import {QueryClient,QueryClientProvider} from '@tanstack/react-query';
        import {createRootRoute,createRoute,createRouter,RouterProvider} from '@tanstack/react-router';
        import {loadCatalog} from '@console/i18n';
        import {SettingsHubView} from '/apps/web/src/features/settings/ui/settings-hub.tsx';
        import {SETTINGS_VIEWS} from '/apps/web/src/shell/settings-views.ts';
        import {parseSettingsSection} from '/apps/web/src/features/settings/domain/catalog.ts';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        const search = new URLSearchParams(location.search);
        const section = search.get("section");
        const focus = search.has("key") ? { key: search.get("key"), entity: search.get("entity") ?? undefined } : undefined;
        if (section) document.documentElement.dataset.experience = "console";
        const root=createRootRoute({component:()=>React.createElement(SettingsHubView,{rows:SETTINGS_VIEWS,section:parseSettingsSection(section),focus,interactive:!!section})});
        const router=createRouter({routeTree:root.addChildren(SETTINGS_VIEWS.map(row=>createRoute({getParentRoute:()=>root,path:row.to})))});
        await router.load();
        createRoot(document.getElementById('root')).render(React.createElement(QueryClientProvider,{client:new QueryClient({defaultOptions:{queries:{retry:false,staleTime:60000}}})},React.createElement(RouterProvider,{router})));
      ` : undefined }],
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  await page.route(/\/settings-test(?:\?.*)?$/, route => route.fulfill({ contentType: "text/html", body: '<html lang="ko"><title>Settings</title><div id="root"></div><script type="module" src="/settings-test.js"></script></html>' }));
}, 60_000);
afterAll(async () => { await page?.close(); await browser?.close(); await server?.close(); });

for (const width of [1440, 390]) for (const theme of ["light", "dark"]) {
  test(`settings links support the keyboard at ${width}px in ${theme}`, async () => {
    await page.setViewportSize({ width, height: 900 });
    await page.route("**/api/v1/**", route => {
      const path = new URL(route.request().url()).pathname;
      const json = path.endsWith("company-domain/request") ? { pending_domain: "example.test" }
        : path.endsWith("employee-number-rules") ? [{ scope_kind: "TENANT", scope_id: "tenant", prefix: "E-", width: 4, next_number: "E-0012" }]
        : path.endsWith("users/me") ? { sign_in_id: "operator@current.test" }
        : path.endsWith("settings") ? { can_change: false, items: [
          { key: "approval.policy.org_structure", kind: { type: "code", allowed: ["none", "route"] }, value: "route", governance: "tenant", source: { layer: "tenant" }, scheduled: [{ value: "none", effective_from: "2026-12-01T00:00:00Z" }] },
          { key: "display.experience", kind: { type: "code", allowed: ["baseline", "console", "warm-clear"] }, value: "baseline", version: "code_default", governance: "tenant", source: { layer: "code_default" }, scheduled: [] },
        ] }
        : { items: [] };
      return route.fulfill({ json });
    });
    await page.goto(`${server.resolvedUrls!.local[0]}settings-test`);
    await page.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
    const main = page.getByRole("main");
    await expect(main.getByRole("heading", { level: 1, name: t("shell.link.settings"), exact: true })).toBeVisible();
    await expect(main.getByRole("region", { name: t("shell.settings.domain"), exact: true })).toContainText("current.test · example.test · 신청 중");
    await expect(main.getByRole("region", { name: t("identifiers.numbering.title"), exact: true })).toContainText("E-0012");
    const approval = main.getByRole("region", { name: "결재", exact: true });
    await expect(approval).toContainText("조직 개편");
    await expect(approval).toContainText("2026. 12. 01.");
    await expect(approval.getByRole("link")).toHaveCount(0);
    // The organization's stored style is not a choice the hub offers.
    await expect(main.getByRole("region", { name: t("settingsHub.key.display.experience"), exact: true })).toHaveCount(0);
    await expect(main).not.toContainText(t("settingsHub.code.baseline"));
    const links = main.getByRole("link");
    await expect(links).toHaveCount(5);
    for (const link of await links.all()) await expect(link.locator("svg[aria-hidden=true]")).toHaveCount(1);
    await page.keyboard.press("Tab");
    await expect(links.first()).toBeFocused();
    for (let i = 1; i < 5; i++) {
      await page.keyboard.press("Tab");
      await expect(links.nth(i)).toBeFocused();
    }
    await page.keyboard.press("Enter");
    await expect(page).toHaveURL(/\/people\/period-locks$/);
    expect(await main.evaluate(el => el.scrollWidth <= el.clientWidth)).toBe(true);
  });
}

for (const status of [403, 503]) test(`one ${status} summary leaves other cards and links available`, async () => {
  await page.route("**/api/v1/tenant/company-domain/request", route => route.fulfill({ status, json: { error: { code: "forbidden", message: "" } } }));
  await page.goto(`${server.resolvedUrls!.local[0]}settings-test`);
  const main = page.getByRole("main");
  await expect(main.getByRole("region", { name: t("shell.settings.domain"), exact: true })).toContainText("확인 불가");
  await expect(main.getByRole("region", { name: t("identifiers.numbering.title"), exact: true })).toContainText("E-0012");
  await expect(main.getByRole("link")).toHaveCount(5);
  await page.unroute("**/api/v1/tenant/company-domain/request");
});

for (const status of [403, 503]) test(`approval ${status} keeps its unavailable state within the card`, async () => {
  await page.route("**/api/v1/settings", route => route.fulfill({ status, json: { error: { code: "forbidden", message: "" } } }));
  await page.goto(`${server.resolvedUrls!.local[0]}settings-test`);
  await expect(page.getByRole("region", { name: "결재", exact: true })).toContainText("확인 불가");
  await expect(page.getByRole("region", { name: t("identifiers.numbering.title"), exact: true })).toContainText("E-0012");
  await page.unroute("**/api/v1/settings");
});

test("a live domain stays visible without a pending request", async () => {
  await page.route("**/api/v1/tenant/company-domain/request", route => route.fulfill({ json: { pending_domain: null } }));
  await page.goto(`${server.resolvedUrls!.local[0]}settings-test`);
  const card = page.getByRole("region", { name: t("shell.settings.domain"), exact: true });
  await expect(card).toContainText("current.test");
  await expect(card).not.toContainText("신청");
  await page.unroute("**/api/v1/tenant/company-domain/request");
});

test("unlabelled policy keys use the unavailable copy", async () => {
  await page.route("**/api/v1/settings", route => route.fulfill({ json: { can_change: true, items: [{ key: "approval.policy.unlabelled", kind: { type: "code", allowed: ["none", "route"] }, value: "route", governance: "tenant", source: { layer: "tenant" }, scheduled: [] }] } }));
  await page.goto(`${server.resolvedUrls!.local[0]}settings-test`);
  const card = page.getByRole("region", { name: "결재", exact: true });
  await expect(card).toContainText("확인 불가");
  await expect(card).not.toContainText("unlabelled");
  await page.unroute("**/api/v1/settings");
});

test("an unavailable identity cannot present a pending request as the live domain", async () => {
  await page.route("**/api/v1/users/me", route => route.fulfill({ status: 503, json: { error: { code: "service_unavailable", message: "" } } }));
  await page.goto(`${server.resolvedUrls!.local[0]}settings-test`);
  await expect(page.getByRole("region", { name: t("shell.settings.domain"), exact: true })).toContainText("확인 불가");
  await expect(page.getByRole("region", { name: t("identifiers.numbering.title"), exact: true })).toContainText("E-0012");
  await page.unroute("**/api/v1/users/me");
});

test("the domain waits for identity while other summaries are ready", async () => {
  let release!: () => void;
  const held = new Promise<void>(done => { release = done; });
  await page.route("**/api/v1/users/me", async route => { await held; await route.fulfill({ json: { sign_in_id: "operator@current.test" } }); });
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}settings-test`);
    await expect(page.getByRole("region", { name: t("identifiers.numbering.title"), exact: true })).toContainText("E-0012");
    const card = page.getByRole("region", { name: t("shell.settings.domain"), exact: true });
    await expect(card.getByRole("status", { name: t("common.loading") })).toBeVisible();
    await expect(card).not.toContainText(t("settingsHub.unknown"));
    release();
    await expect(card).toContainText("current.test");
    await expect(card.getByRole("status")).toHaveCount(0);
  } finally { release(); await page.unroute("**/api/v1/users/me"); }
});

test("an administrator who may change settings gets no screen style choice and no kill switch status or control", async () => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const styleEntry = {
    key: "display.experience",
    kind: { type: "code", allowed: ["baseline", "console", "warm-clear"] },
    default: "console",
    looser_when: "neutral",
    value: "baseline",
    version: { override: "00000000-0000-4000-8000-000000000001" },
    governance: "tenant",
    source: { layer: "tenant", scope_entity_id: null },
    chain: [],
    scheduled: [],
  };
  const writes: string[] = [];
  await page.route("**/api/v1/**", route => {
    const { pathname } = new URL(route.request().url());
    if (route.request().method() !== "GET" || pathname.endsWith("/console/rollout")) writes.push(`${route.request().method()} ${pathname}`);
    const json = pathname.endsWith("/settings") ? { can_change: true, items: [
      { key: "approval.policy.org_structure", kind: { type: "code", allowed: ["none", "route"] }, value: "none", governance: "tenant", source: { layer: "tenant" }, scheduled: [] },
      styleEntry,
    ] }
      : { items: [] };
    return route.fulfill({ json });
  });
  try {
    // A saved link to the retired rollout section opens the overview.
    for (const section of ["overview", "rollout", "operations"]) {
      await page.goto(`${server.resolvedUrls!.local[0]}settings-test?section=${section}`);
      const main = page.getByRole("main");
      await expect(main.getByRole("heading", { level: 1, name: t("shell.link.settings"), exact: true })).toBeVisible();
      if (section !== "operations") {
        // The settings read has drawn its cards before the absence is asked.
        await expect(main.getByRole("region", { name: t("settingsHub.approval"), exact: true })).toBeVisible();
        await expect(main.getByRole("region", { name: t("settingsHub.key.display.experience"), exact: true })).toHaveCount(0);
        continue;
      }
      // The stored style sorts into this section, where the generic policy editor would give it a row and an edit.
      await expect(main.getByText(t("settingsHub.policy.emptySection"), { exact: true })).toBeVisible();
      await expect(main).not.toContainText(t("settingsHub.key.display.experience"));
    }
    // None writes, and the retired Classic fallback status is not even read.
    expect(writes).toEqual([]);
  } finally {
    await page.unroute("**/api/v1/**");
  }
});

test("the overtime record distinguishes an unavailable confirmation from an empty or recorded one", async () => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const settings = { can_change: false, items: [{
    key: "attendance.overtime_recognition", kind: { type: "code", allowed: ["approval", "recorded"] },
    default: "approval", value: "approval", until_confirmed: "recorded" as string | undefined, governance: "tenant", source: { layer: "tenant" },
    scheduled: [], chain: [], legal_basis: null,
  }] };
  const chosen = page.getByText(t("settingsHub.code.approval"), { exact: true });
  const paid = t("settingsHub.policy.beforeConfirmation", { value: t("settingsHub.code.recorded") });
  let status = 503;
  let items: { id: string; confirmed_on: string; rule_reference: string }[] = [];
  await page.route("**/api/v1/**", route => {
    const path = new URL(route.request().url()).pathname;
    if (path.endsWith("/overtime-attestations")) return route.fulfill({ status, json: status === 200 ? { items } : { error: { code: "unavailable" } } });
    return route.fulfill({ json: path.endsWith("/settings") ? settings : { items: [] } });
  });
  await page.goto(server.resolvedUrls!.local[0] + "settings-test?section=operations");
  const confirmation = page.getByRole("region", { name: t("settingsHub.attestation.title") });
  await expect(confirmation).toContainText(t("settingsHub.attestation.effect"));
  await expect(confirmation.getByRole("button", { name: t("common.retry") })).toBeVisible();
  await expect(page.getByText(paid, { exact: true }).first()).toBeVisible();
  await expect(chosen, "only the default is called so").toHaveCount(1);
  await expect(confirmation).not.toContainText(t("settingsHub.attestation.empty"));
  status = 200;
  await confirmation.getByRole("button", { name: t("common.retry") }).click();
  await expect(confirmation).toContainText(t("settingsHub.attestation.empty"));
  items = [{ id: "rule", confirmed_on: "2026-10-05", rule_reference: "Synthetic clause" }];
  settings.items[0]!.until_confirmed = undefined;
  await page.reload();
  await expect(confirmation).toContainText("Synthetic clause");
  await expect(chosen.nth(1), "the value in force").toBeVisible();
  await expect(page.getByText(paid, { exact: true })).toHaveCount(0);
  await expect(confirmation).toContainText(t("settingsHub.attestation.effect"));
  await expect(confirmation).not.toContainText(t("settingsHub.attestation.empty"));
});

test("a link to a planned change opens the setting at its scope, where only that scope's change is taken back", async () => {
  await page.setViewportSize({ width: 1440, height: 900 });
  const key = "attendance.late.grace_minutes";
  const at = "2026-12-29T05:05:00Z";
  const own = { id: "own", scope_entity_id: "site", value: 15, effective_from: at, set_by_name: "Colleague" };
  const above = { ...own, id: "above", scope_entity_id: null, value: 20, set_by_name: "Head office" };
  let scheduled = [own, above];
  const asked: string[] = [];
  const cancelled: string[] = [];
  await page.route("**/api/v1/**", route => {
    const { pathname, searchParams } = new URL(route.request().url());
    if (pathname.endsWith("/cancel")) {
      cancelled.push(pathname);
      scheduled = [above];
      return route.fulfill({ status: 204 });
    }
    if (pathname.endsWith("/history")) {
      asked.push(searchParams.get("entity") ?? "");
      return route.fulfill({ json: { items: [{ id: "h", scope_entity_id: null, value: 10, effective_from: "2026-12-01T00:30:00Z", direction: "loosen", onboarding_exempt: false,
        set_by: "u", set_by_name: "Head office", reason_code: "POLICY_REVIEW", reason_note: null, step_up_assertion_id: "signature", created_at: at }] } });
    }
    if (pathname.endsWith("/settings")) return route.fulfill({ json: { can_change: searchParams.has("entity"), items: [{
      key, kind: { type: "int", unit: "minutes", min: 0, max: 60 }, default: 0, value: 10, governance: "tenant", source: { layer: "tenant" }, chain: [], legal_basis: null,
      scheduled: searchParams.get("entity") === "site" ? scheduled : [above],
    }] } });
    // The place has closed since: it keeps its name and is not offered to anybody choosing.
    if (pathname.endsWith("/legal-entities")) return route.fulfill({ json: { items: [{ id: "entity", current: { name: "Hanbit" }, registrations: [],
      workplaces: [{ id: "site", current: { name: "Old site" }, closed_on: "2026-12-01" }] }] } });
    return route.fulfill({ json: { items: [] } });
  });
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}settings-test?section=workplace&key=${key}&entity=site`);
    const planned = page.getByRole("region", { name: t("settingsHub.inspector.scheduled") });
    const line = (value: number, name: string) => [t("settingsHub.unit.minutes", { value }), t("settingsHub.inspector.from", { date: fmtDateTime(at) }), name].join(" · ");
    await expect(planned.getByText(line(15, "Colleague"), { exact: true })).toBeVisible();
    await expect(planned.getByText(line(20, "Head office"), { exact: true })).toBeVisible();
    const history = page.getByRole("region", { name: t("settingsHub.inspector.history"), exact: true });
    await expect(history).toContainText(`${fmtDateTime("2026-12-01T00:30:00Z")} · Head office`);
    await expect(history).toContainText(t("settingsHub.inspector.signed"));
    expect(asked).toEqual(["site"]);

    await expect(planned.getByRole("button", { name: t("common.cancel") })).toHaveCount(1);
    await planned.getByRole("button", { name: t("common.cancel") }).click();
    await expect(planned.getByText(line(15, "Colleague"), { exact: true })).toHaveCount(0);
    expect(cancelled).toEqual([`/api/v1/settings/${key}/planned/own/cancel`]);
    await expect(planned.getByText(line(20, "Head office"), { exact: true })).toBeVisible();

    const change = page.getByRole("button", { name: t("settingsHub.policy.edit"), exact: true });
    await change.click();
    const sheet = page.getByRole("dialog", { name: t("settingsHub.key.attendance.late.grace_minutes") });
    await expect(sheet).toContainText("Hanbit › Old site");
    await expect(sheet).not.toContainText(t("settingsHub.workplace.tenantScope"));

    // Somebody no list here names is one of many, never the whole company.
    await page.goto(`${server.resolvedUrls!.local[0]}settings-test?section=workplace&key=${key}&entity=person`);
    await change.click();
    await expect(sheet).toContainText(t("settingsHub.workplace.oneScope"));
    await expect(sheet).not.toContainText(t("settingsHub.workplace.tenantScope"));
  } finally {
    await page.unroute("**/api/v1/**");
  }
});
