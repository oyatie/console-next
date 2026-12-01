// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountGalleryEntry, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountGalleryEntry({ name: "pane-grid-scroll", entryPath: "/apps/web/src/ui/pane-grid/pane-grid.gallery.tsx", readySelector: "[data-pane-grid-gallery]" });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test("a different record opens at its top, while the record already shown keeps its place", async () => {
  const { page } = mounted;
  await page.setViewportSize({ width: 1440, height: 900 });
  const body = page.locator('[data-pane="record"] [tabindex="0"]').last();
  const top = () => body.evaluate(el => el.scrollTop);
  const full = page.getByRole("button", { name: t("uiFlexibleColumns.full") });
  // A long record in the console frame, which bounds the pane to the window so its body scrolls.
  await page.evaluate(() => { for (const edge of ["--frame-top", "--frame-bottom"]) document.documentElement.style.setProperty(edge, "0px"); });
  await body.evaluate(el => {
    const rest = el.appendChild(document.createElement("div"));
    rest.style.cssText = "flex: none; height: 3000px";
    el.scrollTop = 2000;
  });
  expect(await top()).toBe(2000);
  // The pane renders again with the same record open: the reader keeps their place.
  await full.click();
  await full.click();
  expect(await top()).toBe(2000);
  // Another record never inherits it: drawn part-way down, its controls move under the pointer as its reads land.
  await page.locator('[aria-selected="false"]').first().click();
  await expect.poll(() => page.locator('[data-pane="record"] bdi').textContent()).toBe("r2");
  expect(await top()).toBe(0);
});
