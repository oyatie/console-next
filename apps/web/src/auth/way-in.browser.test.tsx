// SPDX-License-Identifier: LicenseRef-Proprietary
// Ways into the app: the link that was opened comes back after signing in, a browser that cannot keep a passkey is
// named before anything fails, a lost phone has a person to ask, and an outage is said from the public status file.
import { expect } from "@playwright/test";
import { afterEach, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../lib/gallery-browser-test";

let mounted: MountedGallery | undefined;
afterEach(async () => { await mounted?.close(); mounted = undefined; });

const HELP = "Ask the person who made your account";
type Setting = { search?: string; hash?: string; before?: string; status?: object; login?: number; code?: string };

/** The sign-in page and the pages a sign-in leads to; `login` is what the server answers a passkey, `before` prepares the browser. */
async function mount({ search = "", hash = "", before = "", status, login = 200, code = "" }: Setting = {}) {
  mounted = await mountBrowserModule({
    slug: "way-in-test", lang: "en", readySelector: "main",
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createBrowserHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { configure } from '@console/api';
      import { i18n, loadCatalog } from '@console/i18n';
      ${before}
      const { Login } = await import('/apps/web/src/auth/Login.tsx');
      const { SetupPasskey } = await import('/apps/web/src/auth/SetupPasskey.tsx');
      const later = new Date(Date.now() + 6e5).toISOString();
      const jwt = claims => 'h.' + btoa(JSON.stringify({ sub: 'user', org: 'tenant', ...claims })) + '.s';
      const pair = { token_type: 'Bearer', refresh_expires_at: later, access_token: jwt({}), requires_passkey_setup: false, privacy_consent_accepted: true };
      const ceremony = { ceremony_id: 'c', expires_at: later, challenge: { publicKey: { challenge: 'AA' } } };
      const documents = { version: 'v', sha256: 's', body: 'Terms', privacy: { version: 'v', sha256: 's', body: 'Privacy', policy_url: 'https://policy.example', review_pending: false } };
      window.fetch = async (input, init) => {
        const { pathname, hostname } = new URL(new Request(input, init).url);
        if (hostname.startsWith('status.')) return ${status ? `Response.json(${JSON.stringify(status)})` : "Response.error()"};
        const answers = {
          '/auth/otp/redeem': { ...pair, access_token: jwt({ enrollment: true }), requires_passkey_setup: true, privacy_consent_accepted: false },
          '/onboarding/terms': documents,
          '/auth/privacy-consent/accept': { accepted: true },
          '/auth/passkey/register/start': ceremony,
          '/auth/passkey/register/finish': { sign_in_id: 'cook@bakery' },
          '/auth/passkey/login/start': ceremony,
          '/auth/passkey/login/finish': pair,
          '/auth/logout': {},
        };
        if (pathname.endsWith('/lost-phone')) { window.reported = await new Request(input, init).json(); return new Response(null, { status: 204 }); }
        if (pathname.endsWith('/auth/logout')) { window.signOuts = (window.signOuts ?? 0) + 1; if (window.logoutDown) return Response.json({}, { status: 500 }); }
        const answer = answers[pathname.replace('/api/v1', '')];
        if (pathname.endsWith('/login/start') && ${login} !== 200) return Response.json({ error: { code: 'service_unavailable', message: 'down' } }, { status: ${login} });
        if (pathname.endsWith('/otp/redeem') && ${JSON.stringify(code)}) return Response.json({ error: { code: ${JSON.stringify(code)}, message: 'refused' } }, { status: 401 });
        return answer ? Response.json(answer) : Response.json({ error: { code: 'not_found', message: 'none' } }, { status: 404 });
      };
      i18n.set('en');
      await loadCatalog();
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, owedSignOut: { get: () => !!window.owed, set: on => { window.owed = on; } }, passkeys: { get: async () => window.noPasskey ? null : { id: 'credential' }, create: async () => ({ id: 'credential' }), autofill: async () => false } });
      history.replaceState(null, '', '/login' + ${JSON.stringify(search + hash)});
      const root = createRootRoute();
      const page = path => createRoute({ getParentRoute: () => root, path, component: () => h('main', null, 'page ' + location.pathname + location.search + location.hash) });
      const login = createRoute({ getParentRoute: () => root, path: '/login', component: Login });
      const setup = createRoute({ getParentRoute: () => root, path: '/setup-passkey', component: SetupPasskey });
      const router = createRouter({ routeTree: root.addChildren([login, setup, page('/'), page('/payslips')]), history: createBrowserHistory() });
      await router.load();
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) }, h(RouterProvider, { router })));
    `,
  });
  return mounted.page;
}
const link = `?${new URLSearchParams({ next: "/payslips?month=2027-01#slip" })}`;

test("the link that was opened comes back after signing in", async () => {
  const page = await mount({ search: link });
  await page.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(page.getByRole("main")).toHaveText("page /payslips?month=2027-01#slip");
});

test("the link that was opened comes back after the first sign-in too", async () => {
  const page = await mount({ search: link });
  await page.getByText("First time? Use a sign-in code").click();
  await page.getByRole("textbox", { name: "Sign-in code" }).fill("ABCDE-00001");
  await page.getByRole("button", { name: "Sign in with code" }).click();
  await expect(page.getByRole("checkbox")).toHaveCount(2);
  for (const consent of await page.getByRole("checkbox").all()) await consent.check({ force: true });
  await page.getByRole("button", { name: "Agree and register passkey" }).click();
  await expect(page.getByRole("main")).toHaveText("page /payslips?month=2027-01#slip");
});

test.each(["https://outside.example/", "//outside.example", "/\\outside.example", "/.//outside.example", "/\t/outside.example", "javascript:document.title=1"])("a link that names %j as the next page leads Home", async next => {
  const page = await mount({ search: `?${new URLSearchParams({ next })}` });
  const left: string[] = [];
  page.on("request", request => { if (request.isNavigationRequest()) left.push(request.url()); });
  await page.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(page.getByRole("main")).toHaveText("page /");
  expect(left).toEqual([]);
});

test("a lost phone or a dead code has one line, the same whatever name is typed", async () => {
  const page = await mount({ before: "window.noPasskey = true;" });
  const main = page.getByRole("main");
  await expect(main).toContainText(HELP);
  const said: string[] = [];
  for (const name of ["cook@bakery", "nobody@nowhere"]) {
    await page.getByRole("textbox", { name: "Sign-in ID" }).fill(name);
    await page.getByRole("button", { name: "Continue with sign-in ID" }).click();
    await expect(page.getByRole("status")).toContainText("no passkey you can use on this device");
    said.push(await main.innerText());
  }
  expect(said[0]).toBe(said[1]);
  expect(said[0]!.split(HELP)).toHaveLength(2);
});

test("a lost phone is reported from the sign-in page, with the name already typed and one answer for every name", async () => {
  const page = await mount();
  await page.getByRole("textbox", { name: "Sign-in ID" }).fill("cook@bakery");
  await page.getByText("Report a lost phone").click();
  const report = page.locator("details", { hasText: "Report a lost phone" });
  await expect(report.getByRole("textbox", { name: "Sign-in ID" })).toHaveValue("cook@bakery");
  await report.getByRole("textbox", { name: "Sign-in ID" }).fill("cook at bakery");
  await report.getByRole("button", { name: "Report", exact: true }).click();
  await expect(report.getByRole("textbox", { name: "Sign-in ID" })).toHaveAttribute("aria-invalid", "true");
  await report.getByRole("textbox", { name: "Sign-in ID" }).fill("nobody@nowhere");
  await report.getByRole("button", { name: "Report", exact: true }).click();
  // The form is gone, so the answer has the focus and is read out.
  const answer = page.getByText("If this sign-in ID is right");
  await expect(answer).toBeFocused();
  await expect(answer).toContainText("nobody@nowhere");
  await expect(page.getByRole("main")).not.toContainText(HELP);
  await expect(report).toHaveCount(0);
  const reported = () => page.evaluate(() => (window as unknown as { reported: object }).reported);
  expect(await reported()).toEqual({ identifier: "nobody@nowhere" });
  // A slip of the finger is seen in the answer and typed again.
  await page.getByRole("button", { name: "Type the sign-in ID again" }).click();
  await expect(report.getByRole("textbox", { name: "Sign-in ID" })).toBeFocused();
  await report.getByRole("textbox", { name: "Sign-in ID" }).fill("cook@bakery");
  await report.getByRole("button", { name: "Report", exact: true }).click();
  await expect(answer).toContainText("cook@bakery");
  expect(await reported()).toEqual({ identifier: "cook@bakery" });
});

test("the box for administrators' recovery codes is in nobody else's way", async () => {
  const page = await mount();
  const recovery = page.getByText("Sign in with an administrator’s recovery code");
  await expect(recovery).toBeHidden();
  await page.getByText("First time? Use a sign-in code").click();
  await recovery.click();
  await expect(page.getByRole("button", { name: "Send verification code" })).toBeVisible();
  await expect(page.getByRole("textbox", { name: "Sign-in code" })).toBeVisible();
});

const userAgent = (value: string) => `Object.defineProperty(navigator, 'userAgent', { value: ${JSON.stringify(value)} });`;
const copies = "Object.defineProperty(navigator, 'clipboard', { value: { writeText: async text => { window.copied = text; } } });";
const copied = () => mounted!.page.evaluate(() => (window as unknown as { copied: string }).copied);

test("a chat app's own browser says where to go before anything fails, and hands over the whole address with its code", async () => {
  const page = await mount({ search: link, hash: "#otp=ABCDE-00001&birth=1", before: userAgent("Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 KAKAOTALK 25.1.0") + copies });
  await expect(page.getByRole("main")).toContainText("Signing in doesn’t work inside a chat app");
  const out = page.getByRole("link", { name: "Open in browser" });
  await expect(out).not.toHaveAttribute("target");
  const open = await out.getAttribute("href");
  const address = new URL(new URL(open!).searchParams.get("url")!);
  expect(address.pathname + address.search + address.hash).toBe(`/login${link}#otp=ABCDE-00001&birth=1`);
  await page.getByRole("button", { name: "Copy address" }).click();
  await expect(page.getByRole("button", { name: "Copied" })).toBeVisible();
  expect(await copied()).toBe(address.href);
  // On an iPhone it has the passkey functions and refuses them after the code is used up.
  await expect(page.getByRole("textbox")).toHaveCount(0);
  await expect(page.getByRole("button", { name: /sign in/i })).toHaveCount(0);
});

test("a link that asks for the birth date says so beside the box", async () => {
  const page = await mount({ hash: "#otp=ABCDE-00001&birth=1" });
  expect((await page.getByText("Date of birth").boundingBox())!.width).toBeGreaterThan(50);
});

test("a browser without passkeys offers only the way out, and shows the address when it cannot copy", async () => {
  const page = await mount({ before: "delete globalThis.PublicKeyCredential; Object.defineProperty(navigator, 'clipboard', { value: undefined });" });
  await expect(page.getByRole("main")).toContainText("This browser can’t use passkeys");
  await expect(page.getByRole("textbox")).toHaveCount(0);
  await expect(page.getByRole("button")).toHaveCount(1);
  await page.getByRole("button", { name: "Copy address" }).click();
  await expect(page.getByRole("textbox", { name: "Copy address" })).toHaveValue(/\/login$/);
});

const phone = "window.matchMedia = query => ({ matches: query.includes('coarse'), addEventListener() {}, removeEventListener() {} });";
const lock = (on: boolean) => `PublicKeyCredential.isUserVerifyingPlatformAuthenticatorAvailable = async () => ${on};`;
test("a phone without a screen lock is told to turn it on; one with a lock, and a computer, are told nothing", async () => {
  const words = "Turn on the screen lock";
  await expect((await mount({ before: phone + lock(false) })).getByRole("main")).toContainText(words);
  await mounted!.close();
  await expect((await mount({ before: phone + lock(true) })).getByRole("main")).not.toContainText(words);
  await mounted!.close();
  await expect((await mount({ before: lock(false) })).getByRole("main")).not.toContainText(words);
});

const outage = { schema: 1, evidence_expires_at: new Date(Date.now() + 36e5).toISOString(), components: { api: { status: "major", name: { ko: "Console", en: "Console" } } } };
test("a sign-in the server does not answer says the outage the public status file reports", async () => {
  const page = await mount({ login: 503, status: outage });
  await expect(page.getByRole("main")).not.toContainText("Service outage in progress");
  await page.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(page.getByRole("main")).toContainText("Service outage in progress");
  await expect(page.getByRole("alert")).toHaveCount(1);
  await expect(page.getByRole("link", { name: "View status page" })).toHaveCount(1);
});

test("without a reported outage a sign-in the server does not answer still links the status page; a refusal does not", async () => {
  let page = await mount({ login: 503 });
  await page.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(page.getByRole("link", { name: "View status page" })).toHaveCount(1);
  await mounted!.close();
  page = await mount({ login: 403 });
  await page.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(page.getByRole("alert")).toBeVisible();
  await expect(page.getByRole("alert").getByRole("link")).toHaveCount(0);
});

test("before signing in the page leads to the privacy policy and to the status page", async () => {
  const page = await mount();
  const policy = page.getByRole("link", { name: "Privacy policy" });
  await expect(policy).toHaveAttribute("href", "https://cosskorea.com/privacy");
  await expect(policy).toHaveAttribute("target", "_blank");
  await expect(page.getByRole("link", { name: "View status page" })).toHaveCount(1);
});

test("an expired code and a mistyped one are told apart, and the new link opened over the page asks its birth date", async () => {
  const page = await mount({ hash: "#otp=ABCDE-00001", code: "code_expired" });
  await page.getByRole("button", { name: "Sign in with code" }).click();
  await expect(page.getByRole("alert")).toHaveText("This sign-in code has expired. Ask the person who made your account for a new one.");
  await page.evaluate(() => { location.hash = "otp=ABCDE-00002&birth=1"; });
  await expect(page.getByRole("textbox", { name: "Sign-in code" })).toHaveValue("ABCDE-00002");
  await expect(page.getByRole("textbox", { name: /Date of birth/ })).toBeFocused();
  await expect(page.getByRole("alert")).toHaveCount(0);
  expect(await page.evaluate(() => location.hash)).toBe("");
  await mounted!.close();
  const other = await mount({ hash: "#otp=ABCDE-00001", code: "unauthorized" });
  await other.getByRole("button", { name: "Sign in with code" }).click();
  await expect(other.getByRole("alert")).toContainText("Check for a typing error.");
});

test("a sign-out that did not reach the server says so, with one button that sends it again", async () => {
  const page = await mount({ before: "window.owed = window.logoutDown = true;" });
  const line = page.getByRole("status").filter({ hasText: "Sign-out did not finish" });
  await expect(line).toBeVisible();
  const again = line.getByRole("button", { name: "Try again" });
  await again.click();
  await expect(again).toBeEnabled();
  await expect(line).toBeVisible();

  await page.evaluate("window.logoutDown = false");
  await again.click();
  await expect(line).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Sign in with a passkey" })).toBeEnabled();
  expect(await page.evaluate("[window.owed, window.signOuts]")).toEqual([false, 3]);
});

test("a sign-in that sends the owed sign-out takes its line away, also when it goes no further", async () => {
  const page = await mount({ before: "window.owed = window.logoutDown = window.noPasskey = true;" });
  const line = page.getByRole("status").filter({ hasText: "Sign-out did not finish" });
  await expect(line).toBeVisible();
  await page.evaluate("window.logoutDown = false");
  await page.getByRole("button", { name: "Sign in with a passkey" }).click();
  await expect(page.getByRole("status").filter({ hasText: "no passkey you can use on this device" })).toBeVisible();
  await expect(line).toHaveCount(0);
});
