// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { routeReady } from "../flows";
import { mockEntityCreate } from "../states/entity";
import { failure, id, token, user } from "./fixtures";
import { mockRoute } from "./route";

test.beforeAll(() => loadCatalog("ko"));

const TYPED = "Typed by the first person";
/** The same answer for another person: who it is stands in the token's claims. */
function pairOf(sub: string) {
  const pair = token();
  const [head, claims, tail] = pair.access_token.split(".");
  const next = { ...JSON.parse(Buffer.from(claims!, "base64url").toString()), sub };
  return { ...pair, access_token: [head, Buffer.from(JSON.stringify(next)).toString("base64url"), tail].join(".") };
}

for (const width of [1440, 390]) test(`the next person at the screen finds nothing the one before typed: ${width}px`, async ({ page }) => {
  await page.setViewportSize({ width, height: 844 });
  const fixture = await mockEntityCreate(page);
  let holder: string | null = user.id;
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", () => holder ? { status: 200, json: pairOf(holder) } : { status: 401, json: failure("session_idle_expired") });
  await mockRoute(page, "get", "/api/v1/users/me", () => ({ status: 200, json: { ...user, id: holder ?? user.id } }));
  await page.route("**/api/v1/auth/logout", route => route.fulfill({ status: 204 }));
  const ceremony = { ceremony_id: "test-ceremony", challenge: { publicKey: { challenge: "Y2hhbGxlbmdl" } }, expires_at: "2099-01-01T00:00:00Z" };
  await mockRoute(page, "post", "/api/v1/auth/passkey/login/start", { status: 200, json: ceremony });
  await mockRoute(page, "post", "/api/v1/auth/passkey/login/finish", () => { holder = id(9); return { status: 200, json: pairOf(holder) }; });
  await page.addInitScript(() => {
    class Credential {
      static isConditionalMediationAvailable = async () => false;
      static parseRequestOptionsFromJSON = (options: unknown) => options;
      toJSON() { return { id: "credential" }; }
    }
    Object.defineProperty(window, "PublicKeyCredential", { configurable: true, value: Credential });
    Object.defineProperty(navigator.credentials, "get", { configurable: true, value: async () => new Credential() });
  });
  try {
    await page.goto("/org/entities/new?kind=CORPORATION");
    await routeReady(page);
    const name = page.getByRole("main").getByRole("textbox").first();
    await name.fill(TYPED);
    const kept = () => page.evaluate(typed => [...Object.values(sessionStorage), ...Object.values(localStorage)].filter(value => value.includes(typed)).length, TYPED);
    await expect.poll(kept).toBeGreaterThan(0);

    // Another window of the same person says that the session has ended.
    await page.evaluate(({ org, sub }) => new BroadcastChannel("console.session").postMessage({ lost: JSON.stringify([org, sub]), reason: "session_idle_expired" }),
      JSON.parse(Buffer.from(token().access_token.split(".")[1]!, "base64url").toString()) as { org: string; sub: string });
    const lock = page.getByRole("dialog", { name: t("idle.reauth.title") });
    await expect(lock).toBeVisible();
    await expect(lock.getByRole("button", { name: t("idle.reauth.copy") })).toHaveCount(0);
    await page.keyboard.press("ControlOrMeta+k");
    await expect(page.getByRole("dialog")).toHaveCount(1);
    await page.screenshot({ path: test.info().outputPath("locked.png") });

    holder = null;
    await lock.getByRole("button", { name: t("idle.reauth.signOut") }).click();
    await expect(page).toHaveURL(/\/login/);
    expect(await kept()).toBe(0);
    await page.getByRole("button", { name: t("auth.login.passkey"), exact: true }).click();
    await expect(page).toHaveURL(/\/$/);
    await routeReady(page);

    await expect(async () => {
      if (!page.url().includes("/org/entities/new")) await page.goBack();
      expect(page.url()).toContain("/org/entities/new");
    }).toPass();
    await expect(page).toHaveURL(/\/org\/entities\/new$/);
    await routeReady(page);
    await expect(page.getByRole("main").getByRole("textbox").first()).toHaveValue("");
    expect(await kept()).toBe(0);
  } finally {
    fixture.release();
  }
});
