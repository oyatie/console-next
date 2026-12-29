// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { t } from "@console/i18n";
import { api, open, page, send } from "./register-run.browser-harness";

test.each(["desk", "sheet"])("the chord the register button shows registers from every place Tab stops at (%s)", async which => {
  const form = page.locator(which === "desk" ? 'section[aria-labelledby]:has(input[name="name"])' : '[role="dialog"]').first();
  const stops: string[] = [], silent: string[] = [];
  for (let tabs = 0; ; tabs++) {
    const name = await open(which);
    await name.fill("Hong Gildong");
    await form.getByRole("textbox", { name: new RegExp(`^${t("register.hire")}`) }).fill("2027-01-04");
    await name.focus();
    for (let i = 0; i < tabs; i++) await page.keyboard.press("Tab");
    const at = await form.evaluate(el => el.contains(document.activeElement) ? document.activeElement!.outerHTML.replace(/>.*/s, ">") : null);
    if (!at || (tabs > 0 && await name.evaluate(el => el === document.activeElement))) break;
    stops.push(at);
    api.sent = [];
    await send();
    await expect.poll(() => api.sent.length, { timeout: 1500 }).toBe(1).catch(() => silent.push(at));
  }
  expect(stops.length).toBeGreaterThan(8);
  expect(stops.some(stop => stop.includes(t("uiDate.calendar.open")))).toBe(true);
  expect(silent).toEqual([]);
}, 120_000);
