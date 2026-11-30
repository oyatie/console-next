// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { expect, type Page } from "@playwright/test";
import { routeReady } from "../flows";

const STREAM = "/api/v1/events";
const isStream = (url: string) => new URL(url).pathname === STREAM;

/** The shell's notice that what is shown may be out of date: its realtime stream was live and has been down too long. */
async function staleNotice(page: Page) {
  await loadCatalog("ko");
  return page.getByRole("region", { name: t("live.noticesLabel"), exact: true }).getByRole("status").filter({ hasText: t("live.status.stale") });
}

/** The cut of a stream that was live shows on screen. */
export async function expectStreamDown(page: Page, timeout: number) {
  await expect(await staleNotice(page)).toBeVisible({ timeout });
}

/** The stream is back: the notice leaves. */
export async function expectStreamBack(page: Page, timeout: number) {
  await expect(await staleNotice(page)).toHaveCount(0, { timeout });
}

/**
 * Reloads `page` with its stream refused, so nothing another session writes reaches it. A stream that never opened
 * since the load has nothing to be out of date against, so the screen says nothing; the refused request is the cut.
 */
export async function reloadWithoutStream(page: Page) {
  await page.route(`**${STREAM}`, (r) => r.abort());
  const refused = page.waitForEvent("requestfailed", (r) => isStream(r.url()));
  await page.reload();
  await refused;
  await routeReady(page);
}

/** Lets the stream connect again and waits until it has. */
export async function restoreStream(page: Page, timeout: number) {
  const connected = page.waitForResponse((r) => isStream(r.url()) && r.ok(), { timeout });
  await page.unroute(`**${STREAM}`);
  await connected;
}
