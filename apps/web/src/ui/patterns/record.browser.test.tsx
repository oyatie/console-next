// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { afterAll, beforeAll, expect, test } from "vitest";
import type { MountedGallery } from "../../lib/gallery-browser-test";
import { expectPatternMatrixClean, openPatternFixture, setConsoleViewport } from "./pattern-browser-helpers";

let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await openPatternFixture("record");
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test("Record pattern passes WCAG 2.2 AA matrix, navigates SecNav, and manages overlay sheet", async () => {
  const { page } = mounted;
  await expectPatternMatrixClean(page);
  await setConsoleViewport(page, 1440, 900);

  const personalLink = page.locator('nav a[href="#sec-personal"]');
  await personalLink.click();
  expect(await personalLink.getAttribute("aria-current")).toBe("true");

  await page.getByRole("button", { name: t("uiRecord.edit"), exact: true }).click();
  await page.getByRole("dialog").waitFor();
  expect(await page.getByRole("dialog").count()).toBe(1);
  await page.keyboard.press("Escape");
  expect(await page.getByRole("dialog").count()).toBe(0);
}, 45_000);

// Shift+Tab back up a scrolled record: each focused control stops below the sticky section nav, never under it.
test("Shift+Tab keeps record focus clear of the sticky section nav", async () => {
  const { page } = mounted;
  await setConsoleViewport(page, 1440, 420);
  await page.evaluate(() => {
    const add = (id: string, at: Element, first: boolean) => {
      const button = Object.assign(document.createElement("button"), { id, textContent: id });
      if (first) at.prepend(button); else at.append(button);
    };
    add("focus-top", document.getElementById("sec-basic")!, true);
    add("focus-bottom", document.getElementById("sec-history")!, false);
    window.scrollTo(0, document.documentElement.scrollHeight);
  });
  try {
    await page.locator("#focus-bottom").focus();
    const covered: string[] = [];
    let last = "";
    for (let stop = 0; stop < 20; stop++) {
      await page.keyboard.press("Shift+Tab");
      const at = await page.evaluate(() => {
        const focus = document.activeElement as HTMLElement;
        const bar = document.querySelector("[data-pinned-bar]")!.getBoundingClientRect();
        return { id: focus.id || focus.tagName, top: focus.getBoundingClientRect().top, bar: bar.bottom, inBar: Boolean(focus.closest("[data-pinned-bar]")) };
      });
      if (at.inBar) break;
      last = at.id;
      if (at.top < at.bar - 0.5) covered.push(`${at.id} at ${Math.round(at.top)} under ${Math.round(at.bar)}`);
      if (at.id === "focus-top") break;
    }
    expect(covered).toEqual([]);
    // The walk ended on the top control, so it checked every control between the two.
    expect(last).toBe("focus-top");
  } finally {
    await page.evaluate(() => document.querySelectorAll("#focus-top, #focus-bottom").forEach(el => el.remove()));
  }
}, 45_000);
