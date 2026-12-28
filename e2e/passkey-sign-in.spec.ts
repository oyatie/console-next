// SPDX-License-Identifier: LicenseRef-Proprietary
import { setTimeout as delay } from "node:timers/promises";
import { expect, test, type Page } from "@playwright/test";
import { bootKo } from "../packages/i18n/src/catalogs/boot";
import { passkeyLogin } from "./flows";
import { openTenant } from "./helpers/tenant";
import { expectSignedIn, signOut } from "./shell";

const tags = { tag: ["@auth", "@journey:sign-in", "@tier:pr"] };

test("a refreshed signed-in session needs no passkey assertion", tags, async ({ browser }) => {
  const page = await openTenant(browser, "passkeyrefresh", "로그인 유지");
  const requests: string[] = [];
  page.on("request", request => {
    if (request.url().includes("/auth/passkey/login/")) requests.push(request.url());
  });
  await page.reload();
  await passkeyLogin(page);
  await expectSignedIn(page);
  expect(requests).toEqual([]);
});

test("passkey sign-in reports a missing sign-in screen or session", tags, async ({ page }) => {
  await expect(passkeyLogin(page)).rejects.toThrow("Expected the passkey sign-in button or signed-in shell");
});

test("a link opened while signed out leads to its page after signing in", tags, async ({ browser }) => {
  const page = await openTenant(browser, "passkeylink", "Kept link");
  await signOut(page);
  // A visit sooner than this would cut off the sign-out that is still on its way.
  await expect(page).toHaveURL(/\/login$/);
  await page.goto("/account/privacy");
  await expect(page).toHaveURL(/\/login\?/);
  await page.getByRole("button", { name: bootKo["auth.login.passkey"], exact: true }).click();
  await expectSignedIn(page);
  await expect(page).toHaveURL(/\/account\/privacy$/);
});

const signInButton = (page: Page) => page.getByRole("button", { name: bootKo["auth.login.passkey"], exact: true });

test("signing out holds when the window closes on the press", tags, async ({ browser }) => {
  const page = await openTenant(browser, "signoutclose", "Closed window");
  const context = page.context();
  await signOut(page);
  await page.close();
  const next = await context.newPage();
  await next.goto("/account");
  await expect(signInButton(next)).toBeVisible();
  await expect(next).toHaveURL(/\/login\?/);
});

test("a sign-out pressed without a connection keeps this browser out until the server has ended the session", tags, async ({ browser, request }) => {
  const page = await openTenant(browser, "signoutcut", "Cut line");
  const context = page.context();
  const cookies = (await context.cookies()).map(({ name, value }) => `${name}=${value}`).join("; ");
  const origin = new URL(page.url()).origin;
  await context.route("**/api/**", route => route.abort());
  await signOut(page);
  const owed = page.getByRole("status").filter({ hasText: bootKo["auth.login.signOut.failed"] });
  await expect(owed).toBeVisible();
  await page.goto("/account");
  await expect(page).toHaveURL(/\/login\?/);
  await expect(owed).toBeVisible();

  await context.unroute("**/api/**");
  await owed.getByRole("button", { name: bootKo["auth.login.signOut.retry"], exact: true }).click();
  await expect(owed).toHaveCount(0);
  await expect(signInButton(page)).toBeVisible();
  // The old cookie itself, sent as the browser would.
  const renewal = await request.post(`${origin}/api/v1/auth/token/refresh`, {
    headers: { cookie: cookies, "x-auth-transport": "cookie", origin, "sec-fetch-site": "same-origin" }, data: {},
  });
  expect((await renewal.json()).error.code).toBe("session_signed_out_elsewhere");
});

test("an assertion already being verified completes sign-in exactly once", tags, async ({ browser }) => {
  const page = await openTenant(browser, "passkeyverify", "인증 확인");
  await signOut(page);
  const button = page.getByRole("button", { name: bootKo["auth.login.passkey"], exact: true });
  const finish = "**/api/v1/auth/passkey/login/finish";
  let assertions = 0;
  await page.route(finish, async route => {
    assertions++;
    // Model a slow verification response after the authenticator has already answered.
    await delay(6_000);
    await route.continue();
  });
  await Promise.all([page.waitForRequest(finish), button.click()]);
  await expect(button).toBeDisabled();
  // The application marks its history entry as it signs somebody in: the same address, so no new visit to this page.
  await page.evaluate(() => History.prototype.replaceState.call(history, history.state, ""));
  await passkeyLogin(page);
  await expectSignedIn(page);
  expect(assertions).toBe(1);
});

test("a sign-in whose request went unseen is done once the shell is there", tags, async ({ browser }) => {
  const page = await openTenant(browser, "passkeyunseen", "놓친 인증");
  await signOut(page);
  const button = page.getByRole("button", { name: bootKo["auth.login.passkey"], exact: true });
  const finish = "**/api/v1/auth/passkey/login/finish";
  let assertions = 0;
  await page.route(finish, async route => {
    assertions++;
    await delay(6_000); // the helper must look before the shell is there, on a loaded host too
    await route.continue();
  });
  page.removeAllListeners("request"); // passkeyLogin's own ear: it arrives knowing nothing of the assertion on its way
  await Promise.all([page.waitForRequest(finish), button.click()]);
  await passkeyLogin(page);
  await expectSignedIn(page);
  expect(assertions).toBe(1);
});

test("a refused sign-in fails with the words the page shows", tags, async ({ page }) => {
  await page.route("**/api/v1/auth/passkey/login/start", route => route.abort());
  await page.goto("/login");
  await expect(passkeyLogin(page)).rejects.toThrow(/^Passkey sign-in refused: \S/);
});
