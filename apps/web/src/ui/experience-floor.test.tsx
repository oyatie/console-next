// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { chromium, type Browser, type Page } from "@playwright/test";
import { afterAll, beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { mediaQueries } from "./breakpoints";
import { floorOf } from "./experience-floors";
import { Button, Check, IconButton, ToggleButton } from "./button/button";
import { RowInput } from "./record/inline";
import classes from "./record/record.module.css";

let browser: Browser;
let page: Page;
const tokens = new URL("../../../../packages/tokens/", import.meta.url);

beforeAll(async () => {
  browser = await chromium.launch();
  page = await browser.newPage();
  const app = readFileSync(new URL("../app.css", import.meta.url), "utf8").replace(/@import[^;]+;/g, "");
  const record = readFileSync(new URL("./record/record.module.css", import.meta.url), "utf8")
    .replace(/\.([a-zA-Z][\w-]*)/g, (selector, name: string) => classes[name] ? `.${classes[name]}` : selector);
  // The build expands the named breakpoints; a browser reading the files as written would drop every such block.
  const css = [readFileSync(new URL("tokens.css", tokens), "utf8"), app, record].join("\n")
    .replace(/\(--([\w-]+)\)/g, (query, name: string) => mediaQueries[name as keyof typeof mediaQueries] ?? query);
  const [save, close, select, filter] = ["Save", "×", "Select", "Filter"];
  await page.setContent(`<style>${css}</style>${renderToStaticMarkup(<>
    <Button>{save}</Button><IconButton label="Close">{close}</IconButton>
    <Check checked={false} onChange={() => undefined}>{select}</Check>
    <ToggleButton look="chip" pressed={false}>{filter}</ToggleButton>
    <RowInput aria-label="Name" defaultValue="Example" />
  </>)}`);
}, 60_000);
afterAll(async () => { await browser?.close(); });

const WIDTHS = { desk: 1280, phone: 390 } as const;

const measure = (theme: string) => page.evaluate(({ theme }) => {
  const root = document.documentElement;
  root.dataset.theme = theme;
  root.dataset.experience = "console";
  const controls = [...document.querySelectorAll<HTMLElement>("button, input")];
  return controls.map(el => ({
    name: el.getAttribute("aria-label") || el.textContent || el.outerHTML,
    height: el.getBoundingClientRect().height,
    font: parseFloat(getComputedStyle(el).fontSize),
  }));
}, { theme });

const COMPACT_CONTROLS = new Set(["Filter", "Name"]);

for (const theme of ["light", "dark"]) for (const form of ["desk", "phone"] as const) test(`console ${theme} preserves rendered control and text floors on a ${form}`, async () => {
  const floor = floorOf("console", form);
  await page.setViewportSize({ width: WIDTHS[form], height: 800 });
  const sizes = await measure(theme);
  expect(sizes).toHaveLength(5);
  for (const control of sizes) {
    // Compact inline controls (a row's own input, a filter chip) keep their compact height floor rather than full button touch height.
    const minHeight = COMPACT_CONTROLS.has(control.name) ? (form === "phone" ? 28 : 20) : floor.control;
    expect.soft(control.height, control.name).toBeGreaterThanOrEqual(minHeight);
    expect.soft(control.font, control.name).toBeGreaterThanOrEqual(floor.text);
  }
});

// Console sets --control-text to --text-sm (12px on a desk, 14px on a phone), matching its boards.
test.each(["light", "dark"])("Console draws its buttons at the height and text size its boards do: 24px / 12px on a desk, 44px / 14px on a phone (%s)", async theme => {
  const button = async (form: keyof typeof WIDTHS) => {
    await page.setViewportSize({ width: WIDTHS[form], height: 800 });
    const [save, close] = await measure(theme);
    return { height: save!.height, font: save!.font, icon: close!.height };
  };
  expect(await button("desk")).toEqual({ height: 24, font: 12, icon: 24 });
  expect(await button("phone")).toEqual({ height: 44, font: 14, icon: 44 });
});
