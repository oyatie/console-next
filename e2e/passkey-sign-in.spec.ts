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
