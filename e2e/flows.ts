import { existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { expect, test, type Browser, type BrowserContext, type BrowserContextOptions, type Locator, type Page, type Request } from "@playwright/test";
import type { clickCounter } from "./clicks";
import { expectAccessible } from "./a11y";
import { authenticatorOf, virtualAuthenticator, type Authenticator } from "./auth";
import { CACHE_DIR } from "./slot";
import { readDevSecrets } from "../scripts/dev-secrets";
import { revealUnit } from "./structure-flows";
import { clearShifts, recordShifts } from "./stability";
import { guardConsole } from "./console-guard";
import { guardRawIds } from "./raw-id-guard";
import { fillRegister, openRegistered, pressRegister, receiptOf, registerSheet } from "./helpers/register";
import { pressPasskey } from "./helpers/passkey-press";
import { expectSuccess } from "./helpers/setup-response";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { ko } from "../packages/i18n/src/catalogs/ko";
import { redirectTargets } from "./helpers/route-list";
import { accountControl, expectSignedIn } from "./shell";
import { seededDateStyle } from "./experience";

const loginFinish = (request: Request) => request.method() === "POST" && new URL(request.url()).pathname === "/api/v1/auth/passkey/login/finish";
const verifying = new WeakMap<Page, Request>();

let ipSeq = 0;
const contextOwners = new Map<BrowserContext, string>();
/**
 * A browser context with its own client address: X-Forwarded-For, which the backend honours only from its
 * configured trusted proxy (CONSOLE_TRUSTED_PROXY_*: Vite, or the browser itself on localhost). Every sign-in
 * then has its own per-IP rate-limit bucket, as distinct users do, instead of all tests sharing 127.0.0.1.
 */
export async function newContext(browser: Browser, contextOptions: Pick<BrowserContextOptions, "locale"> = {}) {
  const owner = test.info().testId;
  // Finished tests must not keep their sessions and event streams alive; the worker's vendor is reused.
  for (const [context, prior] of contextOwners) {
    if (prior !== owner && context !== vendor?.context()) await context.close();
  }
  const context = await browser.newContext({
    ...contextOptions,
    extraHTTPHeaders: { "x-forwarded-for": `10.${test.info().parallelIndex}.${process.pid % 256}.${(ipSeq = (ipSeq % 254) + 1)}` },
  });
  // Autofill can submit before the caller returns from goto. Keep only this visit's assertion.
  context.on("page", page => {
    let at = "";
    page.on("framenavigated", frame => {
      if (frame !== page.mainFrame()) return;
      const path = new URL(frame.url()).pathname;
      // A replaceState of the same address fires this too, and the app makes one as it signs in: only an arrival is a visit.
      if (path === "/login" && at !== path) verifying.delete(page);
      at = path;
    });
    page.on("request", request => {
      const path = new URL(request.url()).pathname;
      if (loginFinish(request) && new URL(page.url()).pathname === "/login") verifying.set(page, request);
      else if (path === "/login" ? request.isNavigationRequest() : request.method() === "POST" && path === "/api/v1/auth/logout") verifying.delete(page);
    });
  });
  contextOwners.set(context, owner);
  context.on("close", () => contextOwners.delete(context));
  await context.addInitScript(recordShifts); // layout shifts from the first paint on (e2e/stability.ts)
  guardConsole(context); // React DOM-nesting errors fail the test (e2e/console-guard.ts)
  await guardRawIds(context); // a catalog id painted raw, even for a frame, fails the test (e2e/raw-id-guard.ts)
  return context;
}

/**
 * The tenant-opening modal. Its fields are found inside it: the platform list beside it names rows, checkboxes and an
 * open record after the tenants other tests made, and any of those names may contain a field's label.
 */
const tenantOnboardDialog = (page: Page) => page.getByRole("dialog", { name: ko["tenants.create"], exact: true });
export const tenantNameField = (page: Page) => tenantOnboardDialog(page).getByRole("textbox", { name: ko["tenants.form.name"] });
/** The company domain in the tenant-opening modal, or in `scope` (the domain rename dialog). A Locator has page(). */
export const tenantSlugField = (scope: Page | Locator) => ("page" in scope ? scope : tenantOnboardDialog(scope)).getByRole("textbox", { name: ko["tenants.form.slug"] });

/** The onboarding action belongs to its named modal, separate from the page opener. */
export const tenantOnboardSubmit = (page: Page) => tenantOnboardDialog(page).getByRole("button", { name: ko["tenants.form.submit"], exact: true });

// `audit`: run axe on the screens a helper passes through. Only the specs that test those screens
// (onboarding, recovery) pass true; everywhere else they are set-up steps.

/** Accepts required privacy notice and terms checkboxes unconditionally on /setup-passkey. */
export async function acceptConsent(page: Page) {
  await routeReady(page, "/setup-passkey");
  const privacyCheck = page.getByRole("checkbox", { name: /개인정보 수집·이용/ });
  const termsCheck = page.getByRole("checkbox", { name: /서비스 이용약관/ });
  await expect(privacyCheck).toBeVisible();
  await expect(privacyCheck).toBeEnabled();
  await privacyCheck.press("Space");
  await expect(termsCheck).toBeEnabled();
  await termsCheck.press("Space");
}

/** Reveal the first-time code form before entering a code on /login. */
export async function openCodeSignIn(page: Page) {
  await page.locator("summary").filter({ hasText: "처음이면 로그인 코드" }).click();
  await expect(page.getByLabel("로그인 코드", { exact: true })).toBeVisible();
}

/** One-time code → passkey enrollment, as a first-time user does it. `birth` (ISO date): an employee's own code also asks for it. */
export async function firstSignIn(browser: Browser, code: string, keep?: string, audit = false, { birth, ...contextOptions }: Pick<BrowserContextOptions, "locale"> & { birth?: string } = {}): Promise<Page> {
  // Own context (not browser.newPage()): axe opens a helper page in the same context.
  const page = await (await newContext(browser, contextOptions)).newPage();
  const authn = await virtualAuthenticator(page);
  await page.goto("/login");
  await openCodeSignIn(page);
  if (audit) await expectAccessible(page, "login");
  await page.getByLabel("로그인 코드", { exact: true }).fill(code);
  await page.getByRole("button", { name: "코드로 로그인" }).click();
  if (birth) {
    const field = page.getByRole("textbox", { name: bootKo["auth.login.birth"], exact: true });
    await field.fill(birth.slice(2).replaceAll("-", ""));
    await field.press("Enter");
  }
  await acceptConsent(page);
  const enroll = page.getByRole("button", { name: /동의하고 패스키 등록|패스키 등록/, disabled: false });
  await expect(enroll).toBeVisible();
  if (audit) await expectAccessible(page, "setup passkey");
  await Promise.all([
    expectSuccess(page.waitForResponse(response => loginFinish(response.request())), "post-enrollment sign-in"),
    enroll.click(),
  ]);
  // Without `audit` the sign-in screens are set-up steps: what moved on them is not charged to the next screen this
  // spec checks. With it they are under test, so a move decided after their check still fails this spec. Cleared
  // while the enrolment's own command window still exempts the landing screen's first frames.
  if (!audit) await page.evaluate(clearShifts);
  // Kept before any screen check: the code is spent now, so a red below still leaves later workers this passkey.
  if (keep) writeFileSync(keep, JSON.stringify(await authn.export()));
  await signedInScreen(page, "/setup-passkey");
  return page;
}

/** Also used after link clicks or reloads when an absence assertion needs the destination's settled screen. */
export async function routeReady(page: Page, path?: string, timeout?: number) {
  await page.waitForFunction(({ path }) => {
    const ready = document.querySelector<HTMLElement>("[data-route-ready]");
    return (!path || location.pathname === new URL(path, location.href).pathname)
      && ready?.dataset.routeReady === location.pathname + location.search + location.hash
      && ready.dataset.routeKey === history.state?.__TSR_key;
  }, { path }, { timeout });
}

/** A full load starts the app anew, which takes seconds on a loaded machine: a check made next gets its whole time only once the page is ready. */
async function started(page: Page, limit: number) {
  await routeReady(page, undefined, limit).catch((cause: unknown) => {
    throw new Error(`The page at ${page.url()} never said it was ready (${limit} ms after its load at most)`, { cause });
  });
}

/** Loads a page as its address typed into the browser does, until the page says it is ready. */
export async function gotoAndWait(page: Page, path: string, limit = 30_000) {
  await page.goto(path);
  await started(page, limit);
}

/** A reload finishes loading the document before the app restores the session and its grant scope. */
export async function reloadAndWait(page: Page, limit = 30_000) {
  await page.reload();
  await started(page, limit);
}

/** Expected committed destination, including registered route redirects. */
export function routeTarget(page: Page, path: string) {
  return redirectTargets[new URL(path, page.url()).pathname] ?? path;
}

/**
 * In-app navigation, as the app's own links do it (no reload). A reload re-runs the session refresh,
 * which the server rate-limits per session (60 a minute).
 * The router patches history.pushState, so pushing a path navigates; a page not yet in the app loads it.
 * RouteFrame marks the committed history entry ready after route loaders and the screen's active reads settle.
 */
export async function go(page: Page, path: string, mayRedirect = false) {
  if (!page.url().startsWith("http")) await page.goto(path);
  else {
    const to = new URL(path, page.url());
    await page.evaluate((href) => {
      const key = Math.random().toString(36).slice(2);
      history.pushState({ __TSR_index: ((history.state as { __TSR_index?: number } | null)?.__TSR_index ?? 0) + 1, key, __TSR_key: key }, "", href);
    }, to.href);
  }
  // `mayRedirect`: accept the rendered redirect destination, including a return to the starting pathname.
  await routeReady(page, mayRedirect ? undefined : routeTarget(page, path));
}

async function signedInScreen(page: Page, from: string) {
  await page.waitForURL(url => url.pathname !== from && url.pathname !== "/login");
  await routeReady(page);
  // Newer terms hold a sign-in on their consent screen, which has no shell and signs out itself; vendorPage goes on.
  if (new URL(page.url()).pathname === "/setup-passkey") await expect(page.getByRole("button", { name: bootKo["shell.logout"], exact: true }).first()).toBeVisible();
  else await expectSignedIn(page);
}

/** Either autofill or the explicit button submits one assertion. Only a verified one, or the screen behind it, completes setup. */
export async function passkeyLogin(page: Page) {
  const button = page.getByRole("button", { name: bootKo["auth.login.passkey"], exact: true });
  const shell = accountControl(page);
  if (!verifying.has(page)) {
    await expect(button.or(shell).first(), "Expected the passkey sign-in button or signed-in shell").toBeVisible();
  }
  const signedIn = await shell.isVisible();
  // Autofill can submit while the screen is appearing. Always verify that request if present.
  let request = verifying.get(page);
  if (!request) {
    if (signedIn) return;
    request = await pressPasskey(page, button, shell, loginFinish);
  }
  verifying.delete(page);
  if (request) {
    const response = await request.response();
    if (!response) throw new Error("Passkey verification did not receive a response");
    await expectSuccess(Promise.resolve(response), "passkey sign-in");
  }
  await signedInScreen(page, "/login");
}

/** Reads the code a dialog shows exactly once, then closes it (an account code is "delivered", a tenant code is closed). */
export async function takeCode(page: Page, audit = false): Promise<string> {
  const secret = page.getByRole("dialog").getByLabel(bootKo["common.oneTimeCode"], { exact: true });
  await expect(secret).toBeVisible({ timeout: test.info().timeout });
  if (audit) await expectAccessible(page, "one-time code dialog");
  const code = (await secret.textContent())!.trim();
  await page.getByRole("button", { name: /^(코드 전달 완료|코드 닫기)$/ }).click();
  return code;
}

// The cold-start code works once per database, so the vendor's passkey is kept for the other workers (and
// runs) on that database. scripts/backend-dev.mjs deletes it when it resets the database.
const CACHE = CACHE_DIR;
const VENDOR_PASSKEY = `${CACHE}/vendor-passkey.json`;
const VENDOR_LOCK = `${CACHE}/vendor-passkey.lock`;

/**
 * Runs `body` as the only user of the vendor's passkey across workers: the server refuses a signature counter
 * that does not move forward, so each use starts from the kept passkey and keeps the one it advanced. Between uses
 * no page holds it (keepVendorPasskey drops it): an assertion there, unseen by the kept copy, would move the server's
 * counter past it and the next worker's use would be refused.
 */
async function withVendorPasskey<T>(body: () => Promise<T>): Promise<T> {
  mkdirSync(CACHE, { recursive: true });
  for (;;) {
    try {
      mkdirSync(VENDOR_LOCK); // atomic: exactly one worker creates it
      break;
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== "EEXIST") throw e;
      // a worker killed while holding it leaves it behind; stolen after 120 s (no use takes that long).
      if (Date.now() - (statSync(VENDOR_LOCK, { throwIfNoEntry: false })?.mtimeMs ?? Date.now()) > 120_000) rmSync(VENDOR_LOCK, { recursive: true, force: true });
      await new Promise((r) => setTimeout(r, 200));
    }
  }
  try {
    return await body();
  } finally {
    rmSync(VENDOR_LOCK, { recursive: true, force: true });
  }
}
/** More assertions than one use makes. */
const USE = 20;
/**
 * Starts a use. The server asks for a higher counter, not the next one, so the kept copy first moves past this use: one
 * that dies with its page (a test that timed out) cannot report its count and would lock every later one out.
 */
const takeVendorPasskey = async (page: Page) => {
  const kept = JSON.parse(readFileSync(VENDOR_PASSKEY, "utf8")) as Awaited<ReturnType<Authenticator["export"]>>;
  writeFileSync(VENDOR_PASSKEY, JSON.stringify(kept.map((passkey) => ({ ...passkey, signCount: passkey.signCount + USE }))));
  await authenticatorOf(page).import(kept);
};
/** Ends a use: keeps the page's vendor passkey for the next one, then drops it from the page. */
const keepVendorPasskey = async (page: Page) => {
  const authn = authenticatorOf(page);
  writeFileSync(VENDOR_PASSKEY, JSON.stringify(await authn.export()));
  await authn.clear();
};

let vendor: Page | null = null;
let vendorShiftsCleared: string | null = null;
/** The platform vendor: bootstrapped once per database, then signs in with its passkey. */
export async function vendorPage(browser: Browser) {
  if (vendor?.isClosed()) vendor = null;
  vendor ??= await withVendorPasskey(async () => {
    // Checked under the lock: a worker that waited out the cold start signs in with the passkey it kept.
    if (!existsSync(VENDOR_PASSKEY)) {
      const first = await firstSignIn(browser, readDevSecrets().coldstartOtp, VENDOR_PASSKEY);
      await keepVendorPasskey(first);
      return first;
    }
    const page = await (await newContext(browser)).newPage();
    await virtualAuthenticator(page);
    await takeVendorPasskey(page);
    await page.goto("/login");
    try {
      await passkeyLogin(page);
      return page;
    } finally {
      await keepVendorPasskey(page);
    }
  });
  // A previous terms-publication journey also interrupts the shared vendor account.
  if (new URL(vendor.url()).pathname === "/setup-passkey") {
    await acceptConsent(vendor);
    await vendor.getByRole("button", { name: "동의하고 계속", exact: true }).click();
    await expect(vendor).not.toHaveURL(/\/setup-passkey$/);
  }
  // One page serves every test in the worker: what an earlier test left on it is not this test's. Once per test, so a
  // helper fetching the page again mid-test keeps what this test did. A dialog left open makes the rest of the page
  // inert, and `go` (a client-side navigation) keeps it: the page is reloaded. The shifts are cleared.
  const testId = test.info().testId;
  if (vendorShiftsCleared !== testId) {
    vendorShiftsCleared = testId;
    if (await vendor.locator('[role="dialog"], [role="alertdialog"], dialog[open]').count()) await reloadAndWait(vendor);
    await vendor.evaluate(clearShifts);
  }
  return vendor;
}

/** A step-up with the vendor's passkey (e.g. a code reissue): `body` asserts it with the latest kept counter. */
export async function vendorStepUp<T>(body: () => Promise<T>): Promise<T> {
  const authn = authenticatorOf(vendor!);
  return withVendorPasskey(async () => {
    await authn.clear();
    await takeVendorPasskey(vendor!);
    // Kept even when `body` fails: an assertion it made still advanced the counter the server holds, and a lost
    // count would refuse every later vendor sign-in as a cloned authenticator.
    try {
      return await body();
    } finally {
      await keepVendorPasskey(vendor!);
    }
  });
}


/** Chooses a radio card (ChoiceField) by its accessible name; the card, not the visually hidden input, takes the click. */
export const chooseRadio = (scope: Locator, name: RegExp) => scope.getByRole("radio", { name }).locator("xpath=ancestor::label[1]").click();

/** Clicks a dialog's command that first asks for the signed-in user's own passkey (step-up), and waits for `done`. */
export async function stepUp(dialog: Locator, button: string, done: Locator) {
  await dialog.getByRole("button", { name: button }).click();
  await expect(done).toBeVisible({ timeout: test.info().timeout });
}

// E2E_REUSE=1 keeps the last run's database (playwright.config.ts): what must be unique gets this run's suffix.
const RUN = Date.now().toString(36);
// --repeat-each runs a spec again on the same database, so each repetition gets its own suffix too.
export const unique = (s: string) => {
  const { repeatEachIndex, retry } = test.info();
  return `${s}${process.env.E2E_REUSE === "1" ? `-${RUN}` : ""}${repeatEachIndex ? `-r${repeatEachIndex}` : ""}${retry ? `-try${retry}` : ""}`;
};

type Clicks = ReturnType<typeof clickCounter>;
export const plain = { click: (l: import("@playwright/test").Locator) => l.click(), select: (l: import("@playwright/test").Locator, v: string) => l.selectOption(v).then(() => undefined) };

/** The open proposal card (it takes the panel's place beside the tree or the tables). */
const proposal = (page: Page) => page.getByRole("dialog").filter({ hasText: "아직 저장하지 않았습니다" });

/**
 * Completes the open proposal card and submits it for approval: the effective date is never defaulted, so the
 * card's 「오늘」 preset is one deliberate click (approveAndApply then applies it the same day).
 */
export async function propose(page: Page, reason: string, c: Pick<Clicks, "click"> = plain) {
  const card = proposal(page);
  await c.click(card.getByRole("button", { name: /^오늘/ }));
  await card.getByLabel("사유").fill(reason);
  // With 결재 (the tenant set approval.policy.org_structure = route) it is 「… 상신」 and waits at 결재 0/4; with none
  // (decisions #26, the default) it is 「… 적용」 and applies at once.
  await c.click(card.getByRole("button", { name: /(결재 요청|적용)$/ }));
  await expect(page.locator('.rail-steps [aria-current="step"]')).toHaveText(/^\d+ (결재 0\/4|반영 )/);
}

/**
 * The executive opens the change from its Home row and approves every step on the change's decision card (A13: a
 * list row carries no decision); the drafter then effectuates it from Home. Each side loads Home afresh (a reload):
 * the other person's change is not in its cached lists. Nothing is read from the executive's Home after the last
 * approval, where a due change stays for every apply holder (A15).
 */
export async function approveAndApply(admin: Page, exec: Page, what: RegExp, consequence?: string, c: Pick<Clicks, "click"> = plain) {
  await exec.goto("/");
  await c.click(exec.getByRole("listitem").filter({ hasText: what }).getByRole("link").first());
  for (let i = 0; i < 4; i++) await decideStep(exec, c);
  await admin.goto("/");
  // Each row's button names its change ("교육팀 신설 시행"), so rows are told apart by name alone.
  await c.click(admin.getByRole("listitem").filter({ hasText: what }).getByRole("button", { name: what }));
  // The dialog says what effectuating does before it is done.
  if (consequence) await expect(admin.getByRole("dialog")).toContainText(consequence);
  await c.click(admin.getByRole("dialog").getByRole("button", { name: "조직 변경 시행" }));
  await expect(admin.getByRole("listitem").filter({ hasText: what })).toBeHidden();
}

/**
 * Approves the pending step on the open change page and waits until it is recorded. The page either re-offers the
 * next step's decision itself or, once a receipt shows, offers 「다음 단계(…) 결재 열기」 first. Each step's approve
 * button names its role and place ("인사 단계 승인 (1/4)"), so the recorded one is the one that is gone.
 */
export async function decideStep(page: Page, c: Pick<Clicks, "click"> = plain) {
  // Only the change page's decision card: Home's rows (still on screen while the record loads) carry approve too.
  const approve = page.getByRole("region", { name: "다음 할 일" }).getByRole("button", { name: / 단계 승인 \(\d\/\d\)$/ });
  const openNext = page.getByRole("button", { name: /^다음 단계.* 결재 열기$/ });
  await expect(approve.or(openNext).first()).toBeVisible();
  if (await openNext.isVisible()) await c.click(openNext);
  await expect(approve).toBeEnabled();
  const name = (await approve.textContent())!.trim();
  await c.click(approve);
  await expect(page.getByRole("button", { name, exact: true })).toBeHidden();
}

/** One option of a segmented choice (React Aria radios: the label, not the hidden input, takes the click). */
export const option = (page: Page, group: string, name: string) => page.getByRole("radiogroup", { name: new RegExp(group) }).getByText(name, { exact: true });

/** `number` omitted: the server assigns the next one. */
export type NewEmployee = { name: string; number?: string; unit?: string; position?: string; hired?: string; contractEnd?: string };
/**
 * Registers an employee from their unit's panel (직원 등록 opens with the unit chosen), then opens their record from the
 * receipt, by the 사번 it names.
 */
export async function registerEmployee(admin: Page, e: NewEmployee, c: Pick<Clicks, "click" | "select"> = plain) {
  const registered = admin.waitForResponse((response) => new URL(response.url()).pathname === "/api/v1/employees" && response.request().method() === "POST");
  // The receipt opens the record from the form too, so whether it goes on to the next person stays as it stands.
  await submitRegistration(admin, e, c, null);
  expect((await registered).ok()).toBe(true);
  await expect(receiptOf(admin, e.name)).toBeVisible();
  await routeReady(admin);
  await openRegistered(admin, e.name, e.number);
  await expect(admin.getByRole("heading", { name: new RegExp(e.name), level: 1 })).toBeVisible();
}

export { registerSheet };

/** Fills the 직원 등록 form from the unit's row and registers, closing it unless `next` says otherwise, without waiting for the record (it may be refused). */
export async function submitRegistration(admin: Page, e: NewEmployee, c: Pick<Clicks, "click" | "select"> = plain, next: boolean | null = false) {
  const unit = e.unit ?? "인사부";
  // An open inspector is part of the current chart. Find the hiring unit there without first closing it.
  const current = new URL(admin.url());
  if (current.pathname !== "/org" || [...current.searchParams.keys()].some(key => key !== "sel")) await go(admin, "/org");
  await revealUnit(admin, unit);
  await c.click(admin.getByRole("complementary", { name: unit, exact: true }).getByRole("link", { name: `${unit}에 직원 등록` }));
  await fillRegister(admin, { name: e.name, number: e.number, hired: e.hired ?? kstDate(), contractEnd: e.contractEnd }, c);
  if (e.position) await registerSheet(admin).getByRole("textbox", { name: /^직위/ }).fill(e.position);
  await pressRegister(admin, next, c);
}

/** A YYYY-MM-DD business date in the Korean keyboard form ("2026. 10. 06."): a date field's value, and the day of a timestamp, in every style. */
export const koDate = (ymd: string) =>
  new Intl.DateTimeFormat("ko-KR", { timeZone: "Asia/Seoul", year: "numeric", month: "2-digit", day: "2-digit" }).format(new Date(`${ymd}T00:00:00+09:00`));

/**
 * How a screen shows a YYYY-MM-DD business date in the style the page paints: live pages seed none, so the shipped
 * default's (Console: "2026-10-06"; Classic: koDate's form). Date field values and timestamps keep koDate.
 */
export const shownDate = (ymd: string) => (seededDateStyle(undefined) === "iso" ? ymd : koDate(ymd));

/** A calendar date in Korea `days` from today, as YYYY-MM-DD. */
export const kstDate = (days = 0) =>
  new Intl.DateTimeFormat("en-CA", { timeZone: "Asia/Seoul", year: "numeric", month: "2-digit", day: "2-digit" }).format(new Date(Date.now() + days * 86_400_000));
