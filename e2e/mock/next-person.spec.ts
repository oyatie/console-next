// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Page } from "@playwright/test";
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

/** The first person has typed a company's name; then their session ends in another window of theirs. */
async function lockedWhileTyping(page: Page) {
  const fixture = await mockEntityCreate(page);
  let holder: string | null = user.id;
  await mockRoute(page, "post", "/api/v1/auth/token/refresh", () => holder ? { status: 200, json: pairOf(holder) } : { status: 401, json: failure("session_idle_expired") });
  await mockRoute(page, "get", "/api/v1/users/me", () => ({ status: 200, json: { ...user, id: holder ?? user.id } }));
  await page.route("**/api/v1/auth/logout", route => { holder = null; return route.fulfill({ status: 204 }); });
  const ceremony = { ceremony_id: "test-ceremony", challenge: { publicKey: { challenge: "Y2hhbGxlbmdl" } }, expires_at: "2099-01-01T00:00:00Z" };
  await mockRoute(page, "post", "/api/v1/auth/passkey/login/start", { status: 200, json: ceremony });
  await mockRoute(page, "post", "/api/v1/auth/passkey/login/finish", () => { holder = id(9); return { status: 200, json: pairOf(holder) }; });
  await page.addInitScript(() => {
    class Credential {
      static isConditionalMediationAvailable = async () => false;
      static parseRequestOptionsFromJSON = (options: unknown) => options;
      static parseCreationOptionsFromJSON = (options: unknown) => options;
      toJSON() { return { id: "credential" }; }
    }
    Object.defineProperty(window, "PublicKeyCredential", { configurable: true, value: Credential });
    Object.defineProperty(navigator.credentials, "get", { configurable: true, value: async () => new Credential() });
  });
  await page.goto("/org/entities/new?kind=CORPORATION");
  await routeReady(page);
  await page.getByRole("main").getByRole("textbox").first().fill(TYPED);
  const kept = () => page.evaluate(typed => [...Object.values(sessionStorage), ...Object.values(localStorage)].filter(value => value.includes(typed)).length, TYPED);
  await expect.poll(kept).toBeGreaterThan(0);
  await page.evaluate(({ org, sub }) => new BroadcastChannel("console.session").postMessage({ lost: JSON.stringify([org, sub]), reason: "session_idle_expired" }),
    JSON.parse(Buffer.from(token().access_token.split(".")[1]!, "base64url").toString()) as { org: string; sub: string });
  const lock = page.getByRole("dialog", { name: t("idle.reauth.title") });
  await expect(lock).toBeVisible();
  return { fixture, kept, lock };
}

/** Back to the address the first person typed at: the new person's own empty form. */
async function backToTheForm(page: Page, kept: () => Promise<number>) {
  await expect(async () => {
    if (!page.url().includes("/org/entities/new")) await page.goBack();
    expect(page.url()).toContain("/org/entities/new");
  }).toPass();
  await expect(page).toHaveURL(/\/org\/entities\/new$/);
  await routeReady(page);
  await expect(page.getByRole("main").getByRole("textbox").first()).toHaveValue("");
  expect(await kept()).toBe(0);
}

for (const width of [1440, 390]) test(`the next person at the screen finds nothing the one before typed: ${width}px`, async ({ page }) => {
  await page.setViewportSize({ width, height: 844 });
  const { fixture, kept, lock } = await lockedWhileTyping(page);
  try {
    await expect(lock.getByRole("button", { name: t("idle.reauth.copy") })).toHaveCount(0);
    await page.keyboard.press("ControlOrMeta+k");
    await expect(page.getByRole("dialog")).toHaveCount(1);
    await page.screenshot({ path: test.info().outputPath("locked.png") });

    await lock.getByRole("button", { name: t("idle.reauth.signOut") }).click();
    await expect(page).toHaveURL(/\/login/);
    expect(await kept()).toBe(0);
    await page.getByRole("button", { name: t("auth.login.passkey"), exact: true }).click();
    await expect(page).toHaveURL(/\/$/);
    await routeReady(page);
    await backToTheForm(page, kept);
  } finally {
    fixture.release();
  }
});

test("another person signing in from the lock sees nothing of the screen while their own page is on its way", async ({ page }) => {
  const { fixture, kept, lock } = await lockedWhileTyping(page);
  try {
    let answer = () => undefined as void;
    const held = new Promise<void>(done => { answer = done; });
    const asked = page.waitForRequest(request => request.isNavigationRequest() && new URL(request.url()).pathname === "/");
    await page.route(url => url.pathname === "/", async route => { await held; await route.continue(); });
    // The browser answers no question about a page whose next one is on its way, so the page says itself what it still holds.
    await page.evaluate(typed => addEventListener("beforeunload", () => setInterval(() => console.log(JSON.stringify({
      page: document.getElementById("root")!.innerHTML, text: document.body.innerText.trim(),
      kept: [...Object.values(sessionStorage), ...Object.values(localStorage)].filter(value => value.includes(typed)).length,
    })), 50)), TYPED);
    await lock.getByRole("button", { name: t("idle.reauth.signIn") }).click();
    await asked;
    const said = await page.waitForEvent("console", message => message.text().startsWith('{"page"'));
    expect(JSON.parse(said.text())).toEqual({ page: "", text: "", kept: 0 });
    answer();
    await expect(page).toHaveURL(/\/$/);
    await routeReady(page);
    await backToTheForm(page, kept);
  } finally {
    fixture.release();
  }
});
