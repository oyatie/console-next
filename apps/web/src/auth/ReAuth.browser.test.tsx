// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { createServer, type ViteDevServer } from "vite";
import { AxeBuilder } from "@axe-core/playwright";
import { loadCatalog, t } from "@console/i18n";
import { tr } from "@console/i18n/auth-recovery";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/reauth-test", logLevel: "error", optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "reauth-test", resolveId: id => id === "/reauth-test.js" ? "\0reauth-test" : undefined,
      load: id => id === "\0reauth-test" ? `
        import {createElement as h,useState} from 'react'; import {createRoot} from 'react-dom/client';
        import {configure,session} from '@console/api'; import {loadCatalog} from '@console/i18n';
        import {registerDraft} from '/apps/web/src/lib/react/draft-owner.ts';
        import {useRoutePresentation} from '/apps/web/src/lib/react/announce.ts';
        import {consentDestination} from '/apps/web/src/lib/react/session.ts';
        import {IdleGuard} from '/apps/web/src/auth/IdleGuard.tsx';
        import {watchSession} from '/apps/web/src/auth/idle.ts';
        import '/apps/web/src/app.css';
        import {QueryClient,QueryClientProvider} from '@tanstack/react-query';
        import {createMemoryHistory,createRootRoute,createRoute,createRouter,RouterProvider} from '@tanstack/react-router';
        import {Login} from '/apps/web/src/auth/Login.tsx';
        import {SetupPasskey} from '/apps/web/src/auth/SetupPasskey.tsx';
        configure({baseUrl:location.origin,refresh:{kind:'cookie'},passkeys:{get:async()=>null,create:async()=>null,autofill:async()=>false}});
        await loadCatalog('ko');
        const client=new QueryClient({defaultOptions:{queries:{retry:false}}});
        if(location.search.includes('watch')) watchSession(client,()=>undefined);
        session.set({access_token:'h.'+btoa(JSON.stringify({sub:'user',org:'tenant'}))+'.s',requires_passkey_setup:false});
        const search=new URLSearchParams(location.search);
        if(search.has('draft')) registerDraft('draft',{principal:session.principal,text:()=> '작성 중인 퇴직 경위'});
        if (!search.has('view') && !search.has('screen')) session.expire(search.get('reason'));
        window.end=reason=>session.expire(reason);
        window.signInAgain=()=>session.set({access_token:'h.'+btoa(JSON.stringify({sub:'user',org:'tenant'}))+'.s',requires_passkey_setup:false});
        function Recovery() {
          const [signingIn,setSigningIn]=useState(false);
          window.returnToDraft=()=>setSigningIn(false);
          return h(IdleGuard,{signingIn,onCodeSignIn:()=>{window.destination=consentDestination();setSigningIn(true)}});
        }
        let view=h(Recovery);
        if(search.has('view')) {
          const setup=search.get('view')==='setup';
          session.set({access_token:'h.'+btoa(JSON.stringify({sub:'user',org:'tenant',enrollment:setup}))+'.s',requires_passkey_setup:setup,privacy_consent_accepted:!search.has('consent')});
          const root=createRootRoute();
          const login=createRoute({getParentRoute:()=>root,path:'/login',validateSearch:()=>({code:true}),component:Login});
          const enroll=createRoute({getParentRoute:()=>root,path:'/setup-passkey',component:SetupPasskey});
          const router=createRouter({routeTree:root.addChildren([login,enroll]),history:createMemoryHistory({initialEntries:[setup?'/setup-passkey':'/login?code=true']})});
          await router.load(); view=h(RouterProvider,{router});
          if(search.has('ended')) { session.expire(search.get('ended')); session.leave(); }
        }
        // A screen with a sheet over it, as the app draws one beside the router's root.
        if(search.has('screen')) {
          window.heard=[];
          for(const [on,phase] of [[window,false],[document,true],[document,false]]) on.addEventListener('keydown',event=>window.heard.push(event.key),phase);
          const Screen=({children})=>{ useRoutePresentation('/screen',true); return children; };
          view=h('div',null,h(Screen,null,h('main',null,h('h1',null,'Pay register'),h('b',{style:{visibility:'visible'}},'2,857,500'),h('input',{'aria-label':'Note'}))),h(Recovery));
          document.body.insertAdjacentHTML('beforeend','<div class="overlay" id="sheet">Account number</div>');
        }
        // The app's font policy and boot (main.tsx) never swap a face into a drawn screen; this server keeps the upstream swap
        // faces, so they load before the first render, or one landing later rewraps text under a measurement.
        await Promise.allSettled([...document.fonts].map(face=>face.load()));
        createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client},view));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url?.split("?")[0] !== "/reauth-test") return next();
        res.setHeader("Content-Type", "text/html"); res.end('<!doctype html><html lang="ko"><head><title>다시 로그인</title></head><body><div id="root"></div><script type="module" src="/reauth-test.js"></script></body></html>');
      }); },
    }],
  });
  await server.listen(); browser = await chromium.launch(); page = await (await browser.newContext()).newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

for (const draft of [false, true]) {
  test.each(["session_idle_expired", "session_expired", "session_revoked", "session_signed_out_elsewhere", "session_passkey_reset", "session_deactivated", "unknown"])(`%s initially focuses a safe target (draft=${draft})`, async reason => {
    await page.goto(`${server.resolvedUrls!.local[0]}reauth-test?reason=${reason}${draft ? "&draft" : ""}`);
    const dialog = page.getByRole("dialog", { name: "다시 로그인" });
    await dialog.waitFor();
    await expect.poll(() => dialog.evaluate(el => el.contains(document.activeElement))).toBe(true);
    const expected = reason === "session_deactivated" && !draft ? "SPAN" : "BUTTON";
    await expect.poll(() => page.evaluate(() => document.activeElement?.tagName)).toBe(expected);
    expect(await page.getByRole("button", { name: "저장하지 않고 로그아웃" }).evaluate(el => el === document.activeElement)).toBe(false);
    expect(await dialog.getByRole("button", { name: "코드로 로그인" }).count()).toBe(reason === "session_passkey_reset" ? 1 : 0);
  });
}

test("reset code action leaves the dialog without a logout request", async () => {
  let logouts = 0;
  await page.route("**/api/v1/auth/logout", route => { logouts++; return route.fulfill({ status: 204 }); });
  await page.goto(`${server.resolvedUrls!.local[0]}reauth-test?reason=session_passkey_reset&draft#report`);
  await page.getByRole("button", { name: "코드로 로그인" }).click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { destination: string }).destination)).toBe("/reauth-test?reason=session_passkey_reset&draft#report");
  await expect.poll(() => page.getByRole("dialog").count()).toBe(0);
  expect(logouts).toBe(0);
  await page.evaluate(() => (window as unknown as { returnToDraft: () => void }).returnToDraft());
  await page.getByRole("dialog", { name: "다시 로그인" }).waitFor();
  expect(await page.getByRole("button", { name: "코드로 로그인" }).count()).toBe(1);
});


test("an ended session shows nothing of the screen or the sheet over it, and the sign-in brings both back", async () => {
  type Ended = { end: (reason: string) => void; signInAgain: () => void };
  await page.goto(`${server.resolvedUrls!.local[0]}reauth-test?screen`);
  const note = page.getByRole("textbox", { name: "Note" });
  await note.fill("half a note");
  // What an element shows: its own opacity times that of everything around it.
  const shown = () => page.evaluate(() => ["main b", "#sheet"].map(selector => {
    let opacity = 1;
    for (let el: Element | null = document.querySelector(selector); el; el = el.parentElement) opacity *= Number(getComputedStyle(el).opacity);
    return opacity;
  }));
  expect(await shown()).toEqual([1, 1]);
  await expect.poll(() => page.title()).toBe("Pay register · Console");
  await page.evaluate(() => (window as unknown as Ended).end("session_idle_expired"));
  await page.getByRole("dialog").waitFor();
  expect(await shown()).toEqual([0, 0]);
  // Not the name of the record, also when the page behind changes meanwhile.
  await page.evaluate(() => { document.querySelector("h1")!.textContent = "Another person"; });
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  expect(await page.title()).toBe(t("app.name"));
  expect(await page.getByRole("dialog").evaluate(el => getComputedStyle(el.closest(".overlay")!).opacity)).toBe("1");
  await page.evaluate(() => (window as unknown as Ended).signInAgain());
  await expect.poll(shown).toEqual([1, 1]);
  await expect.poll(() => page.title()).toBe("Another person · Console");
  expect(await note.inputValue()).toBe("half a note");
  await expect.poll(() => note.evaluate(el => el === document.activeElement)).toBe(true);
});

test("no key of the page behind answers while it is locked, and the dialog's own keys do", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}reauth-test?screen`);
  const heard = () => page.evaluate(() => (window as unknown as { heard: string[] }).heard.splice(0));
  await page.getByRole("textbox", { name: "Note" }).focus();
  await page.keyboard.press("Control+k");
  expect(await heard()).toContain("k");
  await page.evaluate(() => (window as unknown as { end: (reason: string) => void }).end("session_deactivated"));
  await page.getByRole("dialog").waitFor();
  await expect.poll(() => page.evaluate(() => document.activeElement?.closest("[data-lock]") !== null)).toBe(true);
  await heard();
  for (const key of ["Control+k", "Meta+k", "Control+Enter", "Alt+Enter", "Escape", "/", "j", "ArrowDown", "F2"]) await page.keyboard.press(key);
  expect((await heard()).filter(key => !["Control", "Meta", "Alt"].includes(key))).toEqual([]);
  let out = 0;
  await page.route("**/api/v1/auth/logout", route => { out++; return route.fulfill({ status: 204 }); });
  await page.keyboard.press("Tab");
  await expect.poll(() => page.evaluate(() => document.activeElement?.tagName)).toBe("BUTTON");
  await page.keyboard.press("Enter");
  await expect.poll(() => out).toBe(1);
  await page.unroute("**/api/v1/auth/logout");
});

test("an ended session closes the person's other window too, and one sign-in opens both", async () => {
  const other = await page.context().newPage();
  const pair = { access_token: `h.${btoa(JSON.stringify({ sub: "user", org: "tenant" }))}.s`, token_type: "Bearer", refresh_expires_at: "2099-01-01T00:00:00Z", requires_passkey_setup: false };
  await other.route("**/api/v1/auth/token/refresh", route => route.fulfill({ json: pair }));
  for (const each of [page, other]) {
    await each.goto(`${server.resolvedUrls!.local[0]}reauth-test?screen&watch`);
    await each.getByRole("textbox", { name: "Note" }).waitFor();
  }
  await page.evaluate(() => (window as unknown as { end: (reason: string) => void }).end("session_idle_expired"));
  await other.getByRole("dialog").waitFor();
  await page.evaluate(() => (window as unknown as { signInAgain: () => void }).signInAgain());
  await expect.poll(() => other.getByRole("dialog").count()).toBe(0);
  await other.close();
});

test.each(["a minute later", "at the first touch"])("a machine woken offline after the idle time shows nothing %s", async when => {
  const asleep = await page.context().newPage();
  await asleep.clock.install();
  await asleep.route("**/api/v1/settings", route => route.fulfill({ json: { items: [{ key: "auth.idle_timeout_minutes", value: 30 }] } }));
  await asleep.route("**/api/v1/auth/token/refresh", route => route.abort());
  await asleep.route("**/api/v1/users/me", route => route.abort());
  const read = asleep.waitForResponse("**/api/v1/settings");
  await asleep.goto(`${server.resolvedUrls!.local[0]}reauth-test?screen&watch`);
  await read;
  const note = asleep.getByRole("textbox", { name: "Note" });
  await note.fill("half a note");
  await note.press("a");
  await asleep.clock.runFor(1_000);
  expect(await asleep.getByRole("dialog").count()).toBe(0);
  // The clock moves on while every timer stands still.
  await asleep.clock.setSystemTime(await asleep.evaluate(() => Date.now()) + 3 * 3_600_000);
  if (when === "a minute later") await asleep.clock.runFor(60_000);
  else await note.press("b");
  await asleep.clock.runFor(1_000);
  await asleep.getByRole("dialog").waitFor();
  await asleep.close();
});

test("a slip's link opened over the sign-in page fills in its code and leaves the address", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}reauth-test?view=login`);
  const code = page.getByLabel(t("auth.login.code"));
  await code.waitFor();
  for (const [link, filled] of [["ABCDE-FGHJK", "ABCDEFGHJK"], ["KJHGF-EDCBA", "KJHGFEDCBA"]] as const) {
    await page.evaluate(otp => { location.hash = `otp=${otp}`; }, link);
    await expect.poll(async () => (await code.inputValue()).replace(/[^0-9A-Z]/g, "")).toBe(filled);
    expect(await page.evaluate(() => location.hash)).toBe("");
  }
});

test.each([["session_deactivated", "idle.reauth.deactivated.bare"], ["tenant_inactive", "common.failed.code.tenant_inactive"]] as const)("the sign-in page says why after %s", async (reason, says) => {
  await page.goto(`${server.resolvedUrls!.local[0]}reauth-test?view=login&ended=${reason}`);
  await page.getByText(t(says)).waitFor();
});

test("code sign-in focuses the single code field", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}reauth-test?view=login`);
  // The app boots after the load event; wait for the field itself so a slow runner cannot outlast the poll.
  await page.getByLabel("일회용 코드").waitFor();
  await expect.poll(() => page.getByLabel("일회용 코드").evaluate(el => el === document.activeElement)).toBe(true);
  expect(await page.getByText("일회용 코드로 로그인", { exact: false }).count()).toBe(0);
});

test.each(["reset", "login", "setup"])("%s recovery screen fits phone and desktop in both themes", async view => {
  await page.route("**/api/v1/onboarding/terms", route => route.fulfill({ json: { version: "terms", sha256: "hash", body: "서비스 이용약관", privacy: { version: "privacy", sha256: "hash", body: "개인정보 수집·이용", policy_url: "https://example.com/privacy", review_pending: false } } }));
  await page.goto(`${server.resolvedUrls!.local[0]}reauth-test?${view === "reset" ? "reason=session_passkey_reset&draft" : `view=${view}`}`);
  if (view === "reset") await page.getByRole("button", { name: "코드로 로그인" }).waitFor();
  if (view === "login") await page.getByLabel("일회용 코드").waitFor();
  if (view === "setup") await page.getByRole("button", { name: /동의하고 패스키 등록/, disabled: false }).waitFor();
  for (const width of [1440, 390]) {
    await page.setViewportSize({ width, height: 900 });
    await page.evaluate(() => document.fonts.ready);
    for (const theme of ["light", "dark"]) {
      await page.locator("html").evaluate((el, nextTheme) => { el.dataset.theme = nextTheme; }, theme);
      expect(await page.evaluate(() => document.scrollingElement!.scrollWidth <= innerWidth)).toBe(true);
      const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
      expect(violations.filter(v => v.impact === "serious" || v.impact === "critical")).toEqual([]);
      await page.screenshot({ path: resolve(`.cache/reauth-test/${view}-${width}-${theme}.png`) });
    }
  }
});

test("the recovery card moves no setup control when its status lands after the terms", async () => {
  await loadCatalog("ko");
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.route("**/api/v1/onboarding/terms", route => route.fulfill({ json: { version: "terms", sha256: "hash", body: "Terms", privacy: { version: "privacy", sha256: "hash", body: "Privacy", policy_url: "https://example.com/privacy", review_pending: false } } }));
  // A tenant's first operator is eligible; its status answers after the terms, as a cold read can.
  await page.route("**/api/v1/auth/recovery/status", async route => {
    await new Promise(done => setTimeout(done, 400));
    await route.fulfill({ json: { eligible: true, is_tenant_ops: true, holder_count: 1, max_holders: 3, contact: null, codes: { remaining: 0, total: 10 } } });
  });
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}reauth-test?view=setup`);
    const controls = [page.getByRole("button", { name: t("auth.setup.register") }), page.getByRole("button", { name: t("auth.setup.cancel") })];
    await controls[0]!.waitFor();
    const shown = await Promise.all(controls.map(control => control.boundingBox()));
    await page.getByText(tr("auth.setup.recovery.title")).first().waitFor();
    expect(await Promise.all(controls.map(control => control.boundingBox()))).toEqual(shown);
  } finally {
    await page.unroute("**/api/v1/auth/recovery/status");
  }
});

test("the recovery card's e-mail field opens only once both required items are confirmed", async () => {
  await loadCatalog("ko");
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.route("**/api/v1/onboarding/terms", route => route.fulfill({ json: { version: "terms", sha256: "hash", body: "Terms", privacy: { version: "privacy", sha256: "hash", body: "Privacy", policy_url: "https://example.com/privacy", review_pending: false } } }));
  await page.route("**/api/v1/auth/recovery/status", route => route.fulfill({ json: { eligible: true, is_tenant_ops: true, holder_count: 1, max_holders: 3, contact: null, codes: { remaining: 0, total: 10 } } }));
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}reauth-test?view=setup&consent=pending`);
    const fields = page.locator('input:not([type="checkbox"]):not([type="hidden"]), textarea');
    const privacy = page.getByRole("checkbox", { name: t("auth.setup.consent.privacy") });
    await privacy.waitFor();
    expect(await page.getByRole("checkbox").count()).toBe(2);
    expect(await fields.count()).toBe(0);
    await privacy.press("Space");
    expect(await fields.count()).toBe(0);
    await page.getByRole("checkbox", { name: t("auth.setup.consent.terms") }).press("Space");
    await page.getByRole("textbox", { name: tr("auth.setup.recovery.channel.EMAIL") }).waitFor();
    expect(await page.getByRole("checkbox", { name: tr("auth.setup.recovery.consent") }).count()).toBe(1);
  } finally {
    await page.unroute("**/api/v1/auth/recovery/status");
  }
});

test("a failed recovery status still opens the setup screen, without the card", async () => {
  await loadCatalog("ko");
  await page.route("**/api/v1/onboarding/terms", route => route.fulfill({ json: { version: "terms", sha256: "hash", body: "Terms", privacy: { version: "privacy", sha256: "hash", body: "Privacy", policy_url: "https://example.com/privacy", review_pending: false } } }));
  await page.route("**/api/v1/auth/recovery/status", route => route.fulfill({ status: 500, json: { code: "internal" } }));
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}reauth-test?view=setup`);
    await page.getByRole("button", { name: t("auth.setup.register") }).waitFor();
    expect(await page.getByText(tr("auth.setup.recovery.title")).count()).toBe(0);
  } finally {
    await page.unroute("**/api/v1/auth/recovery/status");
  }
});
