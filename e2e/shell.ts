// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, type Locator, type Page } from "@playwright/test";
import { bootEn, bootKo, type BootMessageId } from "../packages/i18n/src/catalogs/boot";

type ShellSelectors = Record<"banner" | "account" | "accountText" | "search" | "searchText", string>;
// Console's classes are hashed, so its chrome is found by ids and attributes: the bar is the header that draws the
// chrome (desk and phone), the account the menu trigger, the search the desk bar's shortcut button.
// The account's name is drawn beside the initial on a desk and spoken, not drawn, beside the phone bar's initial.
const consoleSearch = 'header[data-surface="chrome"] button[aria-keyshortcuts~="Meta+K"]';
const consoleShell: ShellSelectors = {
  banner: 'header[data-surface="chrome"]',
  account: ":is(#console-top-account, #console-phone-account)",
  accountText: ":is(#console-top-account > bdi, #console-phone-account > .sr-only)",
  search: consoleSearch,
  searchText: `${consoleSearch} > bdi`,
};

/** Selectors for the Console chrome, safe to compose (`${banner} button`) before any page loads. */
export function shellSelectors(): ShellSelectors {
  return { ...consoleShell };
}

/** Console chrome selectors; shared landmarks and command names stay in the specs. */
export function shell(page: Page) {
  const selectors = shellSelectors();
  return {
    banner: page.getByRole("banner"), navigation: page.getByRole("navigation", { name: bootKo["shell.nav"], exact: true }),
    account: page.locator(selectors.account), accountText: page.locator(selectors.accountText),
    search: page.locator(selectors.search), searchText: page.locator(selectors.searchText),
  };
}

// A bar name in either language, whole: a session may switch the screen to English, and an English bar must not fall
// through to another collapsed button there (the module overflow).
const eitherLanguage = (id: BootMessageId) => `(?:${[bootKo[id], bootEn[id]].map(name => name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})`;
const whole = (id: BootMessageId) => new RegExp(`^${eitherLanguage(id)}$`);
const signOutName = { name: whole("shell.logout") };
// Any name but the module overflow trigger, which Console's bar also shows collapsed.
const notOverflow = new RegExp(`^(?!${eitherLanguage("shell.nav.more")}$)`);

/**
 * The signed-in account control: the account menu trigger (named after the person) when closed, or the sign-out
 * button when the menu is open or the recovery bar is shown. A signed-out page has no bar.
 */
export function accountControl(page: Page) {
  return page.getByRole("banner").getByRole("button", signOutName).or(accountMenuTrigger(page));
}

/** Console's account menu trigger, named after the person: the collapsed button of a bar with no sign-out, other than the module overflow, scope switcher, notifications bell and apps launcher. */
const accountMenuTrigger = (page: Page) =>
  page.getByRole("banner")
    .filter({ hasNot: page.getByRole("button", signOutName) })
    .getByRole("button", { expanded: false, name: notOverflow })
    .and(page.locator(":not(#console-apps-trigger):not(#console-scope-switcher):not(#console-notifications-bell)"));

/** The bar's entry named after the signed-in person: Console's account menu trigger. */
export const accountEntry = (page: Page) => accountMenuTrigger(page);

/** Opens My account from the Console account menu. */
export async function openAccount(page: Page, click: (target: Locator) => Promise<void> = target => target.click()) {
  const menuLink = page.getByRole("banner").getByRole("link", { name: whole("shell.account") });
  await click(accountEntry(page));
  await expect(menuLink).toBeVisible();
  await click(menuLink);
  await expect(page).toHaveURL(/\/account$/);
}

/** A session that ends in use keeps its screen, bar included, under the sign-in-again dialog, which only makes it inert. */
export async function expectSignedIn(page: Page, options?: { timeout?: number }) {
  await expect(accountControl(page)).toBeVisible(options);
  await expect(page.getByRole("dialog", { name: whole("idle.reauth.title") })).toBeHidden();
}

/** Signed in as this person: the bar's entry to My profile is named after them. */
export async function expectSignedInAs(page: Page, name: string) {
  await expect(accountEntry(page)).toHaveAccessibleName(name);
  await expectSignedIn(page);
}

/** A control of the bar: opened from Console's account menu when not directly visible (e.g. recovery bar). */
export async function barControl(page: Page, control: (bar: Locator) => Locator) {
  const target = control(page.getByRole("banner"));
  await expectSignedIn(page);
  if (!(await target.isVisible())) await accountMenuTrigger(page).click();
  return target;
}

/** Signs out from Console's account menu (or recovery bar). */
export async function signOut(page: Page) {
  await (await barControl(page, bar => bar.getByRole("button", signOutName))).click();
}

/** Once the Console bar is drawn and matches the current viewport width, returns the active locale's boot labels. */
async function chrome(page: Page) {
  await expect(page.locator(shellSelectors().banner)).toBeVisible();
  const html = page.locator("html");
  // Console draws its desk or phone bar from the width's media query, which a resize changes a frame later: the
  // other width's account control must be gone before this width's bar is the one queried.
  await expect(page.locator(await phone(page) ? "#console-top-account" : "#console-phone-account")).toHaveCount(0);
  return { words: (await html.getAttribute("lang")) === "en" ? bootEn : bootKo };
}

/** Console's phone layout (PHONE_QUERY in apps/web/src/shell/console/shell.tsx). */
const phone = (page: Page) => page.evaluate(() => matchMedia("(max-width: 767px)").matches);

/**
 * Shows the module navigation and returns it with every module link in it: Console's bars are always drawn, and the
 * modules that do not fit are opened from the overflow trigger.
 */
export async function openNav(page: Page) {
  const { words } = await chrome(page);
  const nav = page.getByRole("navigation", { name: words["shell.nav"], exact: true });
  await expect(nav.getByRole("link").first()).toBeVisible();
  // The overflow trigger loads on its own. Until it has, the desk bar keeps an empty slot for it, and the phone bar a
  // stand-in of the same name, straight in its list item, that does nothing.
  if (await nav.locator(":scope > div:not([aria-hidden]), li:has(button)").count()) {
    const more = nav.getByRole("button", { name: words["shell.nav.more"], exact: true }).and(nav.locator("div > button"));
    if ((await more.getAttribute("aria-expanded")) !== "true") await more.click();
    await expect(more).toHaveAttribute("aria-expanded", "true");
  }
  await expect(nav).toBeVisible();
  return nav;
}

/**
 * Opens a vertical app link from the shell chrome: clicks the link directly if shown, or opens the Console Apps
 * launcher popover and clicks the link inside it.
 */
export async function openAppLink(page: Page, name: string) {
  const link = page.getByRole("link", { name, exact: true }).first();
  const trigger = page.locator("#console-apps-trigger");
  await expect(link.or(trigger)).toBeVisible();
  if (!(await link.isVisible()) && (await trigger.isVisible())) {
    await trigger.click();
    await expect(link).toBeVisible();
  }
  await link.click();
}

/** Sets the colour theme from the chrome: the toggle is named for the theme it turns to. */
export async function setTheme(page: Page, theme: "light" | "dark") {
  const html = page.locator("html");
  const { words } = await chrome(page);
  // Console's account menu loads on its own and, with no theme chosen, applies the system's when it mounts: the theme
  // in force is read once it has.
  await expectSignedIn(page);
  if ((await html.getAttribute("data-theme")) !== theme) {
    const name = words[theme === "dark" ? "shell.theme.toDark" : "shell.theme.toLight"];
    await (await barControl(page, bar => bar.getByRole("button", { name, exact: true }))).click();
  }
  await expect(html).toHaveAttribute("data-theme", theme);
}

/** Sets the language from the chrome's language select. */
export async function setLocale(page: Page, locale: "ko" | "en") {
  const html = page.locator("html");
  const { words } = await chrome(page);
  if ((await html.getAttribute("lang")) !== locale) {
    await (await barControl(page, bar => bar.getByRole("combobox", { name: words["shell.locale"], exact: true }))).selectOption(locale);
  }
  await expect(html).toHaveAttribute("lang", locale);
}

/** The bar's to-do entry: Console's module link to the to-do list, its count in the link's badge. Named in Korean. */
export function needsMe(page: Page) {
  return page.getByRole("navigation", { name: bootKo["shell.nav"], exact: true }).locator('a[href="/"]');
}

/**
 * The element that scrolls the page's content: #main on desk widths, or html in Console's phone layout so the browser
 * can fold its bars.
 */
export async function scroller(page: Page) {
  await chrome(page);
  return await phone(page) ? page.locator("html") : page.locator("#main");
}
