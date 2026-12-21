// SPDX-License-Identifier: LicenseRef-Proprietary
import { existsSync, readFileSync } from "node:fs";
import { expect, test as base, type Page } from "@playwright/test";
import { virtualAuthenticator } from "../auth";
import { newContext, passkeyLogin } from "../flows";
import { keepPasskey, passkeyFile, personaWorld } from "./world";
import type { Who, World } from "./world-types";

/** Signs `who` in with their kept passkey, in a context of their own; the passkey stays on the page for step-ups. */
async function signIn(browser: import("@playwright/test").Browser, who: Who) {
  expect(existsSync(passkeyFile(who)), `no kept passkey for ${who}: the world was not built on this database`).toBe(true);
  const page = await (await newContext(browser)).newPage();
  await (await virtualAuthenticator(page)).import(JSON.parse(readFileSync(passkeyFile(who), "utf8")));
  await page.goto("/login");
  await passkeyLogin(page);
  await keepPasskey(who, page);
  return page;
}

/**
 * The bearer the page sends, taken from its first API call after a reload (the app keeps it in memory). `refresh`
 * reloads for a fresh one, for when the server answers 401.
 */
export async function sessionOf(page: Page) {
  let token = "";
  const refresh = async () => {
    const next = page.waitForRequest((r) => r.url().includes("/api/v1/") && Boolean(r.headers().authorization));
    await page.reload();
    token = (await next).headers().authorization!;
    return token;
  };
  await refresh();
  return { bearer: () => token, refresh };
}

type Fixtures = {
  /** The persona world, built on first use and reused while the database lives (e2e/persona/world.ts). */
  world: World;
  /** A signed-in page for `who`; its passkey is kept again when the test ends, counter and all. */
  as: (who: Who) => Promise<Page>;
};

export const test = base.extend<Fixtures>({
  world: [async ({ browser }, use) => use(await personaWorld(browser)), { timeout: 3_600_000 }],
  as: async ({ browser, world }, use) => {
    expect(world.slug).toBeTruthy();
    const pages: [Who, Page][] = [];
    await use(async (who) => {
      const page = await signIn(browser, who);
      pages.push([who, page]);
      return page;
    });
    for (const [who, page] of pages) await keepPasskey(who, page).catch(() => undefined);
  },
});
export { expect } from "@playwright/test";
