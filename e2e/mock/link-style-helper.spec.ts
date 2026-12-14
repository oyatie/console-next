// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { rawAnchors } from "../helpers/link-style";
import { screens } from "../states/registry";
import { mockScreen } from "./screen";

const home = screens[0], where = home.path;
// Each finding without its computed colour and line, which differ by engine and theme.
const named = (found: string[]) => found.map(f => f.replace(/ \(rgb.*\)$/, ""));

// The live link walks judge every route with rawAnchors, so the helper is proved here on the real Console shell.
test("rawAnchors passes console's own links and still catches the browser's look", async ({ page, storageState }) => {
  const fixture = await mockScreen(page, home, "populated");
  try {
    await page.goto(where);
    await expect(page.locator("html")).toHaveAttribute("data-experience", "console");
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    await expect(page.locator("a").first()).toBeAttached();
    expect(await rawAnchors(page, where, storageState)).toEqual([]);
    // A page whose painted attribute does not match the seeded experience is reported.
    await page.locator("html").evaluate(html => { html.dataset.experience = "other"; });
    expect(await rawAnchors(page, where, storageState)).toContain(`${where}: paints other, not the seeded console`);
    await page.locator("html").evaluate(html => { html.dataset.experience = "console"; });

    // Outside running text (a <p> draws its links in-text): an underline at rest in the link's own colour, a link
    // in the browser's own look, and a link without contrast.
    await page.getByRole("main").evaluate(main => main.insertAdjacentHTML("afterbegin", `<div>
      <a id="drawn" href="/drawn" style="text-decoration-line: underline">drawn</a>
      <a id="raw" href="/raw" style="all: revert">raw</a>
      <a id="faint" href="/faint" style="color: rgb(250, 250, 250)">faint</a></div>`));
    // Console underlines every link at rest in its own colour; raw UA colours and faint contrast are still caught.
    expect(named(await rawAnchors(page, where, storageState))).toEqual([
      `[light] ${where}: UA colour: raw`,
      `[light] ${where}: axe color-contrast: #faint`,
      `[dark] ${where}: UA colour: raw`,
    ]);

    await page.locator("html").evaluate(html => html.style.setProperty("--link-decoration", "underline"));
    const underlined = named(await rawAnchors(page, where, storageState)).filter(f => f.includes(": underline at rest: "));
    expect(underlined).toEqual([]);
    expect(fixture.unexpected).toEqual([]);
  } finally { await page.close(); fixture.release(); }
});
