// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountGalleryEntry, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await mountGalleryEntry({ name: "pane-grid-head", entryPath: "/apps/web/src/ui/pane-grid/pane-grid.gallery.tsx", readySelector: "[data-pane-grid-gallery]" });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test("a side pane's head keeps its height when its body starts to overflow", async () => {
  const { page } = mounted;
  await page.setViewportSize({ width: 1440, height: 900 });
  // The console style's row is shorter than the head's controls, so only there could the head be squeezed to its minimum.
  await page.evaluate(() => { document.documentElement.dataset.experience = "console"; });
  const head = page.locator('[data-pane="record"] > header');
  const body = page.locator('[data-pane="record"] [data-scroll-restoration-id]');
  const fits = await head.evaluate(el => el.getBoundingClientRect().height);
  expect(await body.evaluate(el => el.scrollHeight > el.clientHeight)).toBe(false);
  await body.evaluate(el => { el.appendChild(document.createElement("div")).style.minHeight = "3000px"; });
  expect(await body.evaluate(el => el.scrollHeight > el.clientHeight)).toBe(true);
  expect(await head.evaluate(el => el.getBoundingClientRect().height)).toBe(fits);
});
