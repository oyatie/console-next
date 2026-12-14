// SPDX-License-Identifier: LicenseRef-Proprietary
import type { DepOptimizationOptions } from "vite";
import type { Locator, Page } from "@playwright/test";
import { chromium, expect, firefox, webkit } from "@playwright/test";
import { e2eBrowser } from "../../../../e2e/browser";
export { chromium, type Browser, type BrowserContext, type Page } from "@playwright/test";

export const browserEngine = () => ({ chromium, firefox, webkit }[e2eBrowser()]);

// Virtual fixtures evade Vite's scanner, so every package the page can import is listed and prebundled before the browser loads React.
// Discovery stays off: a package found mid-file re-ran the optimizer, and with HMR off a page loading across that run got two Reacts.
// With discovery off Vite never reads `entries`, so every package must be in `include`; browser-test.test.ts names any that is missing.
export const browserTestOptimizeDeps: DepOptimizationOptions = {
  include: ["react", "react/jsx-runtime", "react/jsx-dev-runtime", "react-dom", "react-dom/client", "react-dom/server", "@tanstack/react-query", "@tanstack/react-router", "intl-messageformat", "lucide-react", "@internationalized/date", "openapi-fetch", "react-aria-components", "exceljs"],
  noDiscovery: true,
};

export async function openBrowserTestPage(page: Page, url: string, ready: Locator) {
  await page.goto(url, { waitUntil: "commit", timeout: 0 });
  await waitForBrowserTestPage(page, ready);
}

export async function waitForBrowserTestPage(page: Page, ready: Locator) {
  // The enclosing Vitest hook/test owns the budget; unrelated resources are not a render signal.
  await ready.waitFor({ timeout: 0 });
  await settleFonts(page);
}

/** A page opened with `?platform=<name>` reports that system as a browser on it would, so a test can draw its key caps. */
export const platformFromAddress = (page: Page) => page.addInitScript(() => {
  const platform = new URLSearchParams(location.search).get("platform");
  if (!platform) return;
  Object.defineProperty(navigator, "platform", { value: platform });
  // Chromium reports its own system here first, so the named one has to be the only one.
  Object.defineProperty(navigator, "userAgentData", { value: undefined });
});

/** Loads every UI face, drawn or not: text that first asks for a face later would be measured in a fallback it then leaves. */
export const settleFonts = (page: Page) => page.evaluate(async () => { await Promise.allSettled([...document.fonts].map(face => face.load())); });

/** Presses Escape in a dialog opened from the keyboard: it takes focus a frame after it shows, and hears Escape only from then. */
export async function pressEscapeIn(page: Page, dialog: Locator) {
  await expect.poll(() => dialog.evaluate(node => node.contains(document.activeElement))).toBe(true);
  await page.keyboard.press("Escape");
}

/** The trigger of the `SelectField` with this label: its name is the shown value, a space, then the label. */
export const selectTrigger = (page: Page, label: string) =>
  page.getByRole("button", { name: new RegExp(` ${label.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`) });
