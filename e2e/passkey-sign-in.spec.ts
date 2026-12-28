// SPDX-License-Identifier: LicenseRef-Proprietary
import { setTimeout as delay } from "node:timers/promises";
import { expect, test } from "@playwright/test";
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
  await passkeyLogin(page);
  await expectSignedIn(page);
  expect(assertions).toBe(1);
});

test("an assertion answered before anybody asks for it completes sign-in", tags, async ({ browser }) => {
  const page = await openTenant(browser, "passkeyanswered", "인증 완료");
  await signOut(page);
  await expect(page).toHaveURL(/\/login/);
  // A new document has none of the application's own screens yet, so the sign-in page stays while they are held.
  await page.goto("/login");
  const button = page.getByRole("button", { name: bootKo["auth.login.passkey"], exact: true });
  await expect(button).toBeEnabled();
  let release = () => {};
  const released = new Promise<void>(done => { release = done; });
  await page.route(url => !url.pathname.startsWith("/api/v1/auth/"), async route => { await released; await route.continue(); });
  // The application marks its history entry once the answer is in; that is no new visit to the sign-in page.
  const marked = page.waitForEvent("framenavigated", frame => new URL(frame.url()).pathname === "/login");
  await Promise.all([marked, button.click()]);
  const login = passkeyLogin(page);
  await delay(1_000);
  release();
  await login;
  await expectSignedIn(page);
});
