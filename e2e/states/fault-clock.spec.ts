// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { installFaultClock } from "./fault-clock";

test("the fault clock counts retries per document: a route change keeps the count, a reload starts it over", async ({ page }) => {
  const probe = "/fault-clock-probe", read = "/api/fault-clock-probe";
  await page.route(url => url.pathname === probe, route => route.fulfill({ contentType: "text/html",
    body: `<!doctype html><title>probe</title><script>window.read = () => fetch("${read}").then(r => r.status)</script>` }));
  await page.route(url => url.pathname === read, route => route.fulfill({ status: 503, body: "{}" }));
  const jumps: number[] = [];
  const fastForward = page.clock.fastForward.bind(page.clock);
  page.clock.fastForward = async time => { jumps.push(Number(time)); return fastForward(time); };
  await installFaultClock(page, request => new URL(request.url()).pathname === read);
  const fault = async (expected: number[]) => {
    expect(await page.evaluate(() => (window as unknown as { read: () => Promise<number> }).read())).toBe(503);
    await expect.poll(() => jumps).toEqual(expected);
  };

  await page.goto(probe);
  await fault([2_000]);
  await page.evaluate(() => history.pushState(null, "", "?view=other"));
  await fault([2_000, 4_000]);
  await page.reload();
  await fault([2_000, 4_000, 2_000]);
});
