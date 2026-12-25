// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import type { Page } from "../../lib/browser-test";
import { phoneShellFixture } from "./shell-phone.browser-fixture";

// What the shell around a form that is a page of its own does to its focus and its unsaved input: the page held as it
// opens, the bar, the tabs and the search.
let shell: Awaited<ReturnType<typeof phoneShellFixture>>;
let page: Page;
beforeAll(async () => {
  shell = await phoneShellFixture();
  page = shell.page;
}, 60_000);
afterAll(async () => { await shell?.close(); });

/** Whoever edits people in the whole tenant may register one without a place. */
const REGISTRAR = [{ domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: "TENANT" } }];
const form = () => page.getByRole("region", { name: t("register.title"), exact: true });
const nameField = () => form().locator('input[name="name"]');
const hireField = () => form().getByRole("textbox", { name: new RegExp(`^${t("register.hire")}`) });
const warning = () => form().getByText(t("register.unsaved"), { exact: true });
const screen = (title: string) => page.locator(`[data-phone-screen="${title}"]`);
const runLink = () => page.getByRole("navigation", { name: t("register.mode.label"), exact: true }).getByRole("link", { name: t("register.mode.run"), exact: true });

/** The registration page, reached from another one, with a name typed. */
async function register(typed = "Hong Gildong") {
  await page.evaluate(() => { if (location.protocol !== "about:") localStorage.clear(); });
  await shell.open("LINKED", { width: 1440, entries: REGISTRAR });
  await page.getByRole("button", { name: "go-register", exact: true }).click();
  await element(nameField()).toBeFocused();
  await page.keyboard.type(typed);
}
/** A key kept down: every keydown after the first is a repeat. */
async function hold(key: string) {
  for (let i = 0; i < 4; i++) await page.keyboard.down(key);
  await page.keyboard.up(key);
}

test("holding Enter on Cancel or on a link warns without leaving, and a second press leaves", async () => {
  for (const way of [() => form().getByRole("button", { name: t("common.cancel"), exact: true }), runLink]) {
    await register();
    await way().focus();
    await hold("Enter");
    await element(warning()).toBeVisible();
    await element(nameField()).toHaveValue("Hong Gildong");
    // The browser's own Back, kept down, is not a second press either.
    expect(await page.evaluate(() => document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", altKey: true, repeat: true, bubbles: true, cancelable: true })))).toBe(false);
    await page.keyboard.press("Enter");
    await element(form()).toHaveCount(0);
  }
});

test("a double click on Cancel or on a link is one press: it warns without leaving", async () => {
  for (const way of [() => form().getByRole("button", { name: t("common.cancel"), exact: true }), runLink]) {
    await register();
    await way().dblclick();
    await element(warning()).toBeVisible();
    await element(nameField()).toHaveValue("Hong Gildong");
    await way().click();
    await element(form()).toHaveCount(0);
  }
});

test("the search is a way out: it warns once, and the same destination again leaves", async () => {
  await register();
  const search = async () => {
    await page.keyboard.press("ControlOrMeta+k");
    const palette = page.getByRole("dialog", { name: t("shell.jumpLabel"), exact: true });
    await element(palette.locator("input")).toBeFocused();
    await page.keyboard.type(t("shell.link.todo"));
    const first = palette.getByRole("menuitem").first();
    await element(first).toContainText(t("shell.link.todo"));
    // A row reached with the keys is opened even while people are still being searched for.
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Home");
    await element(first).toHaveAttribute("data-focused", "true");
    await page.keyboard.press("Enter");
  };
  await search();
  await element(warning()).toBeVisible();
  await element(nameField()).toHaveValue("Hong Gildong");
  await search();
  await element(screen("Home")).toBeVisible();
});

test("a link pressed while the registration is being sent says why it waits", async () => {
  await register();
  const saved = Promise.withResolvers<void>();
  await page.route("**/api/v1/employees", async route => {
    if (route.request().method() !== "POST") return route.fallback();
    await saved.promise;
    await route.fulfill({ status: 201, json: { employee: { id: "e9", name: "Hong Gildong", employee_number: "9", updated_at: "2026-11-19T00:00:00Z" }, warnings: [] } });
  });
  const waits = form().getByText(t("register.sending"), { exact: true });
  await hireField().fill("2027-01-04");
  await page.keyboard.press("ControlOrMeta+Enter");
  await element(form().getByRole("button", { name: t("common.cancel"), exact: true })).toBeDisabled();
  await element(waits).toHaveCount(0);
  await runLink().click();
  await element(waits).toBeVisible();
  saved.resolve();
  await element(form().getByRole("status").filter({ hasText: "Hong Gildong" })).toBeVisible();
  await element(waits).toHaveCount(0);
  await runLink().click();
  await element(screen("Run")).toBeVisible();
});

test("a warning about leaving gives way to what the server says once the registration is sent", async () => {
  for (const status of [403, 500]) {
    await register();
    await page.route("**/api/v1/employees", route => route.request().method() === "POST"
      ? route.fulfill({ status, json: { error: { code: status === 403 ? "forbidden" : "internal", message: "", support_ref: "019a0000-0000-7000-8000-000000000001" } } })
      : route.fallback());
    await hireField().fill("2027-01-04");
    await runLink().click();
    await element(warning()).toBeVisible();
    await nameField().focus();
    await page.keyboard.press("ControlOrMeta+Enter");
    await element(form().getByRole("alert")).toBeVisible();
    await element(warning()).toHaveCount(0);
    await element(form().getByRole("button", { name: t("requestOutcome.check"), exact: true })).toHaveCount(status === 500 ? 1 : 0);
    await element(nameField()).toHaveValue("Hong Gildong");
    if (status === 500) continue;
    // The warning went with the send, so the next way out asks again.
    await runLink().click();
    await element(warning()).toBeVisible();
    await element(nameField()).toHaveValue("Hong Gildong");
  }
});

test("quick clicks inside the form each count while the warning shows", async () => {
  await register();
  await runLink().click();
  await element(warning()).toBeVisible();
  // Opens and closes the further rows, and changes nothing typed.
  const further = form().getByRole("group", { name: t("register.extra.title"), exact: true }).locator("button[aria-expanded]").first();
  const was = await further.getAttribute("aria-expanded");
  await further.dblclick();
  await element(warning()).toBeVisible();
  await element(further).toHaveAttribute("aria-expanded", was!);
});

/** The registration page reached while the shell holds it, by a link inside the held page or by one in the bar, which keeps the focus. */
async function openHeld(link: "inside" | "bar") {
  await shell.open("LINKED", { width: 1440, entries: REGISTRAR });
  await page.evaluate(link => {
    const root = document.getElementById("root")!;
    const go = [...document.querySelectorAll("button")].find(button => button.textContent === "go-register")!;
    const bar = document.body.appendChild(Object.assign(document.createElement("button"), { textContent: "Bar" }));
    if (link === "bar") bar.focus();
    root.inert = true;
    go.click();
  }, link);
  await element(page.locator('input[name="name"]')).toBeVisible();
}
const free = () => page.evaluate(() => { document.getElementById("root")!.inert = false; });

// Keys pressed while the page is held go nowhere; the field that took the focus among them would keep the end of a name.
test.each(["inside", "bar"] as const)("a name typed on while the page is still held as it opens is never cut into the form (link %s)", async link => {
  await openHeld(link);
  await page.evaluate(() => {
    let keys = 0;
    addEventListener("keydown", () => { if (++keys === 4) document.getElementById("root")!.inert = false; });
  });
  await page.keyboard.type("Kim Taejun Second", { delay: 60 });
  await element(nameField()).toBeFocused();
  await element(nameField()).toHaveValue("");
});

test.each([["inside", false], ["bar", false], ["inside", true]] as const)("the name takes the focus once a page still held as it opens is freed, unless the focus went elsewhere (link %s, elsewhere %s)", async (link, elsewhere) => {
  const settle = () => page.evaluate(() => new Promise(resolve => setTimeout(resolve, 100)));
  await openHeld(link);
  const bar = page.locator("button", { hasText: /^Bar$/ });
  if (elsewhere) await bar.focus();
  await settle();
  await element(page.locator('input[name="name"]')).not.toBeFocused();
  await free();
  if (elsewhere) await settle();
  await element(elsewhere ? bar : nameField()).toBeFocused();
});

// Pressing a field before the form takes the focus begins this person: a refusal then goes back to where the send came from.
test.each([403, 500])("a person begun by pressing a field right after the page is freed keeps the focus in the form after a %i", async status => {
  await openHeld("inside");
  await page.keyboard.type("Kim");
  await free();
  await hireField().click();
  await page.route("**/api/v1/employees", route => route.request().method() === "POST"
    ? route.fulfill({ status, json: { error: { code: status === 403 ? "forbidden" : "internal", message: "", support_ref: "019a0000-0000-7000-8000-000000000001" } } })
    : route.fallback());
  await nameField().fill("Hong Gildong");
  await hireField().fill("2027-01-04");
  await page.keyboard.press("ControlOrMeta+Enter");
  await element(form().getByRole("alert")).toBeVisible();
  await element(status === 500 ? form().getByRole("button", { name: t("requestOutcome.check"), exact: true }) : hireField()).toBeFocused();
});

test("closing the page's own tab from the keyboard keeps the focus on its X while the page holds, and a second press closes it", async () => {
  await register();
  const strip = page.getByRole("navigation", { name: t("shell.tabs.label"), exact: true });
  const close = strip.getByRole("button", { name: t("shell.tabs.closeOne", { name: t("register.title") }), exact: true });
  await close.focus();
  await page.keyboard.press("Enter");
  await element(warning()).toBeVisible();
  await element(close).toBeFocused();
  await page.keyboard.press("Enter");
  await element(form()).toHaveCount(0);
  await element(close).toHaveCount(0);
  // The tab beside it takes the focus, so the keyboard stays in the strip.
  await expect.poll(() => strip.evaluate(nav => nav.contains(document.activeElement))).toBe(true);
});

test("half a start date is unsaved input, and none once it is erased", async () => {
  await register("");
  await hireField().fill("2027. 1");
  await runLink().click();
  await element(warning()).toBeVisible();
  await hireField().fill("");
  await runLink().click();
  await element(screen("Run")).toBeVisible();
});
