// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "@playwright/test";
import { experienceState } from "../experience";
import { rawAnchors } from "../helpers/link-style";
import { screens } from "../states/registry";
import { mockScreen } from "./screen";

const home = screens[0], where = home.path;
// Each finding without its computed colour and line, which differ by engine and theme.
const named = (found: string[]) => found.map(f => f.replace(/ \(rgb.*\)$/, ""));

// The live link walks judge every route with rawAnchors, so the helper is proved here on the real shell in each style.
// Warm-clear keeps Classic's link look, so the underline is accepted for Console alone, not for every style but Classic.
for (const style of ["console", "baseline", "warm-clear"] as const) test.describe(`link style check in ${style}`, () => {
  test.use({ storageState: experienceState(style) });

  test(`rawAnchors passes ${style}'s own links and still catches the browser's look`, style === "baseline" ? { tag: "@baseline" } : {}, async ({ page, storageState }) => {
    const fixture = await mockScreen(page, home, "populated");
    try {
      await page.goto(where);
      await expect(page.locator("html")).toHaveAttribute("data-experience", style);
      await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
      await expect(page.locator("a").first()).toBeAttached();
      expect(await rawAnchors(page, where, storageState)).toEqual([]);
      // A seed that is not the painted style is reported: judged by Console's seed, a Classic page would lose its underline rule.
      const other = style === "console" ? "baseline" : "console";
      expect(await rawAnchors(page, where, experienceState(other))).toContain(`${where}: paints ${style}, not the seeded ${other}`);

      // Outside running text (a <p> draws its links in-text): an underline at rest in the link's own colour, a link
      // in the browser's own look, and a link without contrast.
      await page.getByRole("main").evaluate(main => main.insertAdjacentHTML("afterbegin", `<div>
        <a id="drawn" href="/drawn" style="text-decoration-line: underline">drawn</a>
        <a id="raw" href="/raw" style="all: revert">raw</a>
        <a id="faint" href="/faint" style="color: rgb(250, 250, 250)">faint</a></div>`));
      // Console underlines every link at rest in its own colour; in Classic that is the browser's look.
      const underline = (theme: string) => style === "console" ? [] : [`[${theme}] ${where}: underline at rest: drawn`];
      expect(named(await rawAnchors(page, where, storageState))).toEqual([
        ...underline("light"),
        `[light] ${where}: UA colour: raw`,
        `[light] ${where}: axe color-contrast: #faint`,
        ...underline("dark"),
        `[dark] ${where}: UA colour: raw`,
      ]);

      // The seed decides, not the page: a Classic page whose token draws Console's underline is still judged as Classic.
      await page.locator("html").evaluate(html => html.style.setProperty("--link-decoration", "underline"));
      const underlined = named(await rawAnchors(page, where, storageState)).filter(f => f.includes(": underline at rest: "));
      expect(underlined.length > 0, underlined.join("\n")).toBe(style !== "console");
      expect(fixture.unexpected).toEqual([]);
    } finally { await page.close(); fixture.release(); }
  });
});
