// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { t } from "@console/i18n";
import type { Page } from "../lib/browser-test";
import { serveReAuth } from "./reauth-browser-fixture";

let served: Awaited<ReturnType<typeof serveReAuth>>;
let page: Page;
/** More windows of the same browser, still empty: each test takes its own and closes it. */
let windows: Page[];
beforeAll(async () => {
  served = await serveReAuth("lock-test");
  page = served.page;
  windows = await Promise.all(Array.from({ length: 6 }, () => page.context().newPage()));
}, 60_000);
afterAll(() => served?.close());

/** What the amount on the screen and the sheet over it show: the own opacity times that of everything around. */
const opacities = (on: Page) => on.evaluate(() => ["main b", "#sheet"].map(selector => {
  let opacity = 1;
  for (let el: Element | null = document.querySelector(selector); el; el = el.parentElement) opacity *= Number(getComputedStyle(el).opacity);
  return opacity;
}));

test("an ended session shows nothing of the screen or the sheet over it, and the sign-in brings both back", async () => {
  type Ended = { end: (reason: string) => void; signInAgain: () => void };
  await page.goto(`${served.url}?screen`);
  const note = page.getByRole("textbox", { name: "Note" });
  await note.fill("half a note");
  const shown = () => opacities(page);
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
  await page.goto(`${served.url}?screen`);
  const heard = () => page.evaluate(() => (window as unknown as { heard: string[] }).heard.splice(0));
  await page.getByRole("textbox", { name: "Note" }).focus();
  await page.keyboard.press("Control+k");
  expect(await heard()).toContain("k");
  await page.evaluate(() => (window as unknown as { end: (reason: string) => void }).end("session_deactivated"));
  await page.getByRole("dialog").waitFor();
  await expect.poll(() => page.evaluate(() => document.activeElement?.closest("[data-session-lock]") !== null)).toBe(true);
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
  const other = windows.pop()!;
  const pair = { access_token: `h.${btoa(JSON.stringify({ sub: "user", org: "tenant" }))}.s`, token_type: "Bearer", refresh_expires_at: "2099-01-01T00:00:00Z", requires_passkey_setup: false };
  await other.route("**/api/v1/auth/token/refresh", route => route.fulfill({ json: pair }));
  for (const each of [page, other]) {
    await each.goto(`${served.url}?screen&watch`);
    await each.getByRole("textbox", { name: "Note" }).waitFor();
  }
  await page.evaluate(() => (window as unknown as { end: (reason: string) => void }).end("session_idle_expired"));
  await other.getByRole("dialog").waitFor();
  await page.evaluate(() => (window as unknown as { signInAgain: () => void }).signInAgain());
  await expect.poll(() => other.getByRole("dialog").count()).toBe(0);
  await other.close();
});

test("another person signing in from the lock finds the page empty before anything loads, and the first one's other window says so", async () => {
  const [mine, other] = [windows.pop()!, windows.pop()!];
  let answer = () => undefined as void;
  const held = new Promise<void>(done => { answer = done; });
  await mine.route(url => url.pathname === "/", async route => { await held; await route.fulfill({ contentType: "text/html", body: "<title>Mine</title>" }); });
  for (const each of [mine, other]) {
    await each.goto(`${served.url}?screen&watch`);
    await each.getByRole("textbox", { name: "Note" }).fill("half a note");
  }
  await mine.evaluate(() => (window as unknown as { end: (reason: string) => void }).end("session_idle_expired"));
  await mine.getByRole("dialog").waitFor();
  // Read in the same turn: nothing is left to draw between the sign-in and the answer.
  const left = await mine.evaluate(() => {
    (window as unknown as { signInAgain: (sub: string) => void }).signInAgain("other");
    return [document.body.innerText.trim(), document.querySelectorAll("input, main, #sheet, [role=dialog]").length];
  });
  expect(left).toEqual(["", 0]);
  await other.getByText(t("idle.taken")).waitFor();
  expect(await other.locator("input, #sheet, [role=dialog]").count()).toBe(0);
  expect(await other.title()).toBe(t("app.name"));
  for (const width of [1440, 390]) {
    await other.setViewportSize({ width, height: 900 });
    await other.screenshot({ path: resolve(`.cache/lock-test/taken-${width}.png`) });
  }
  answer();
  await expect.poll(() => mine.title()).toBe("Mine");
  await mine.close();
  await other.close();
});

/** A page whose machine slept past the idle time, with `half a note` typed before. */
async function slept(offline: boolean) {
  const asleep = windows.pop()!;
  await asleep.clock.install();
  await asleep.route("**/api/v1/settings", route => route.fulfill({ json: { items: [{ key: "auth.idle_timeout_minutes", value: 30 }] } }));
  await asleep.route("**/api/v1/users/me", route => route.abort());
  const ready = Promise.all([asleep.waitForResponse("**/api/v1/settings"), asleep.waitForResponse("**/auth/ReAuth.tsx*")]);
  await asleep.goto(`${served.url}?screen&watch`);
  await ready;
  await asleep.waitForLoadState("networkidle");
  const note = asleep.getByRole("textbox", { name: "Note" });
  await note.fill("half a not");
  await note.press("e");
  await asleep.clock.runFor(1_000);
  expect(await opacities(asleep)).toEqual([1, 1]);
  if (offline) await asleep.route("**/*", route => route.abort());
  // The clock moves on while every timer stands still.
  await asleep.clock.setSystemTime(await asleep.evaluate(() => Date.now()) + 3 * 3_600_000);
  return { asleep, note };
}

const PAIR = { access_token: `h.${btoa(JSON.stringify({ sub: "user", org: "tenant" }))}.s`, token_type: "Bearer", refresh_expires_at: "2099-01-01T00:00:00Z", requires_passkey_setup: false };

test.each(["a second later", "at the first touch"])("a machine woken without any connection hides %s, signs nobody out, and goes on once it is back", async when => {
  const { asleep, note } = await slept(true);
  if (when === "a second later") await asleep.clock.runFor(1_000);
  else await note.press("b");
  await asleep.clock.runFor(1_000);
  await asleep.getByText(t("idle.reauth.offline")).waitFor();
  expect(await opacities(asleep)).toEqual([0, 0]);
  expect(await asleep.title()).toBe(t("app.name"));
  const typed = await note.inputValue();
  expect(typed).toMatch(/^half a note/);
  await asleep.keyboard.type("zz");
  expect(await note.inputValue()).toBe(typed);
  expect(await asleep.getByRole("dialog").count()).toBe(0);
  await asleep.unroute("**/*");
  await asleep.route("**/api/v1/auth/token/refresh", route => route.fulfill({ json: PAIR }));
  await asleep.clock.runFor(6_000);
  await expect.poll(() => opacities(asleep)).toEqual([1, 1]);
  expect(await asleep.getByText(t("idle.reauth.offline")).count()).toBe(0);
  await expect.poll(() => asleep.title()).toBe("Pay register · Console");
  expect(await note.inputValue()).toBe(typed);
  await asleep.close();
});

test("a woken page hides before the server is asked, says when no answer comes, and a late one opens it", async () => {
  const { asleep, note } = await slept(false);
  let answer = () => undefined as void;
  const held = new Promise<void>(done => { answer = done; });
  await asleep.route("**/api/v1/auth/token/refresh", async route => { await held; await route.fulfill({ json: PAIR }); });
  await asleep.clock.runFor(1_000);
  await expect.poll(() => opacities(asleep)).toEqual([0, 0]);
  expect(await asleep.getByText(t("idle.reauth.offline")).count()).toBe(0);
  await asleep.keyboard.press("x");
  await asleep.clock.runFor(5_000);
  await asleep.getByText(t("idle.reauth.offline")).waitFor();
  answer();
  await expect.poll(() => asleep.getByText(t("idle.reauth.offline")).count()).toBe(0);
  await asleep.clock.runFor(1_000);
  await expect.poll(() => opacities(asleep)).toEqual([1, 1]);
  expect(await note.inputValue()).toBe("half a note");
  await asleep.close();
});

test("a server that says no after a sleep locks the page, and only then", async () => {
  const { asleep, note } = await slept(false);
  await asleep.route("**/api/v1/auth/token/refresh", route => route.fulfill({ status: 401, json: { error: { code: "session_idle_expired", message: "ended" } } }));
  await asleep.clock.runFor(2_000);
  await asleep.getByRole("dialog").waitFor();
  expect(await opacities(asleep)).toEqual([0, 0]);
  expect(await note.inputValue()).toBe("half a note");
  await asleep.close();
});

test("a lock whose dialog cannot be loaded says so, lets nothing reach the page, and brings the dialog once it can", async () => {
  const cut = windows.pop()!;
  await cut.route("**/auth/ReAuth.tsx*", route => route.abort());
  await cut.goto(`${served.url}?screen&watch`);
  const note = cut.getByRole("textbox", { name: "Note" });
  await note.fill("half a note");
  await cut.evaluate(() => (window as unknown as { end: (reason: string) => void }).end("session_idle_expired"));
  await cut.getByText(t("idle.reauth.offline")).waitFor();
  expect(await opacities(cut)).toEqual([0, 0]);
  await cut.keyboard.type("zz");
  await cut.keyboard.press("Tab");
  await cut.keyboard.type("zz");
  expect(await note.inputValue()).toBe("half a note");
  await cut.screenshot({ path: resolve(".cache/lock-test/offline.png") });
  await cut.unroute("**/auth/ReAuth.tsx*");
  await cut.getByRole("dialog").waitFor({ timeout: 15_000 });
  expect(await note.inputValue()).toBe("half a note");
  await cut.close();
});
