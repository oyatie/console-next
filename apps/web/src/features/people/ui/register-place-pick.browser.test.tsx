// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { t } from "@console/i18n";
import { created, openRegisterDesk } from "./register-desk.browser-harness";

let desk: Awaited<ReturnType<typeof openRegisterDesk>>;
beforeAll(async () => { desk = await openRegisterDesk("register-place-pick", created); }, 60_000);
afterAll(() => desk?.close());

test.each(["press", "tab"] as const)("the place box stands before its search has come, and keeps the %s it had", async how => {
  const { page, open } = desk, search = Promise.withResolvers<void>(), scripts = "**/register-place-pick.tsx*";
  await page.route(scripts, async route => { await search.promise; await route.continue(); });
  try {
    const { form } = await open();
    const label = { name: t("register.place.label"), exact: true }, held = form.getByRole("textbox", label), box = form.getByRole("combobox", label);
    await element(held).toHaveAttribute("placeholder", t("register.place.unitPlaceholder"));
    // The middles of the icon and the arrow beside the text.
    const beside = () => form.locator("svg").evaluateAll((all, name) => all.filter(one => one.parentElement!.closest("div")!.querySelector(`input[placeholder="${name}"]`))
      .map(one => { const at = one.getBoundingClientRect(); return at.x + at.width / 2; }), t("register.place.unitPlaceholder"));
    const before = await held.boundingBox(), drawn = await beside();
    expect(drawn).toHaveLength(2);
    if (how === "press") await held.click();
    else await held.focus();
    search.resolve();
    await element(box).toBeFocused();
    await element(page.getByRole("listbox")).toHaveCount(how === "press" ? 1 : 0);
    const after = (await box.boundingBox())!;
    expect([after.x, after.y, after.height]).toEqual([before!.x, before!.y, before!.height]);
    expect(await beside()).toEqual(drawn);
  } finally {
    search.resolve();
    await page.unroute(scripts);
  }
});
