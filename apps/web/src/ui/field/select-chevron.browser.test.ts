// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { afterAll, beforeAll, expect, test } from "vitest";
import { browserEngine, type Browser, type Page } from "../../lib/browser-test";
import { parseCss } from "../../../../../scripts/check-ds-refs.mjs";
import { mediaQueries } from "../breakpoints";

let browser: Browser;
let page: Page;
const sheets: Record<string, string> = {
  "packages/tokens/tokens.css": readFileSync("packages/tokens/tokens.css", "utf8"),
  "apps/web/src/app.css": readFileSync("apps/web/src/app.css", "utf8").replace(/@import[^;]+;/g, ""),
};

/** The chevron stroke of a select off the frame and one on it, in light and dark themes: "none" where there is none. */
const chevrons = (files: Record<string, string>) => page.evaluate((css) => {
  document.querySelector("style")!.textContent = css;
  const root = document.documentElement, found: Record<string, string[]> = {};
  for (const theme of ["light", "dark"]) {
    root.dataset.theme = theme;
    found[theme] = [...document.querySelectorAll("select")].map(select => {
      const image = getComputedStyle(select).backgroundImage;
      return image === "none" ? image : image.match(/stroke='%23([\da-f]{6})'/i)?.[1] ?? image;
    });
  }
  return found;
},
  // The build expands the named breakpoints; a browser reading the files as written would drop every such block.
  Object.values(files).join("\n").replace(/\(--([\w-]+)\)/g, (query, name: string) => mediaQueries[name as keyof typeof mediaQueries] ?? query),
);

const LIGHT = "55616d", DARK = "c3cdd8";
// Off the frame, then on it. Console's frame is dark in the light theme too.
const DRAWN = {
  light: [LIGHT, DARK],
  dark: [DARK, DARK],
};

beforeAll(async () => {
  browser = await browserEngine().launch();
  page = await browser.newPage();
  await page.setContent('<style></style><select class="field__input"><option>A</option></select><header data-surface="chrome"><select class="field__input"><option>A</option></select></header>');
}, 60_000);
afterAll(async () => { await browser?.close(); });

test("a select's chevron is drawn for the ground it sits on, in light and dark themes", async () => {
  expect(await chevrons(sheets)).toEqual(DRAWN);
});

test("every chevron declaration decides at least one case", async () => {
  const cut: string[] = [];
  for (const file of Object.keys(sheets)) for (let n = 0; ; n++) {
    let seen = 0, label = "";
    const sheet = parseCss(sheets[file]!, file);
    sheet.walkDecls(decl => {
      // By a chevron token's name, or by the chevron's path, so an inline copy of the image counts too.
      if (!/chevron|m6 9 6 6 6-6/.test(`${decl.prop}:${decl.value}`) || seen++ !== n) return;
      label = `${file}: ${decl.prop}: ${decl.value.slice(0, 32)}`;
      decl.remove();
    });
    if (!label) break;
    cut.push(label);
    expect(await chevrons({ ...sheets, [file]: sheet.toString() }), `without ${label}`).not.toEqual(DRAWN);
  }
  expect(cut).toHaveLength(6);
});
