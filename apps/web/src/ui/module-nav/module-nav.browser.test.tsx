// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { AxeBuilder } from "@axe-core/playwright";
import { afterAll, beforeAll, expect, test } from "vitest";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, type Browser, type BrowserContext, type Page } from "../../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let context: BrowserContext;
let page: Page;

beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false,
    cacheDir: ".cache/module-nav-test",
    logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: {
      host: "127.0.0.1",
      port: 0,
      watch: null,
      hmr: false,
      fs: { allow: [resolve("."), dirname(realpathSync("node_modules/pretendard"))] },
    },
    plugins: [{
      name: "module-nav-test",
      resolveId: id => id === "/module-nav-test.js" ? "\0module-nav-test" : undefined,
      load: id => id === "\0module-nav-test" ? `
        import React from 'react';
        import { createRoot } from 'react-dom/client';
        import { loadCatalog } from '@console/i18n';
        import '/apps/web/src/app.css';
        import '/apps/web/src/gallery/gallery.css';
        await loadCatalog(document.documentElement.lang);
        const { default: Gallery } = await import('/apps/web/src/ui/module-nav/module-nav.gallery.tsx');
        createRoot(document.getElementById('root')).render(React.createElement('main', null, React.createElement(Gallery)));
      ` : undefined,
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  context = await browser.newContext();
  await context.route(/\/module-nav-test-(ko|en)$/, route => route.fulfill({
    contentType: "text/html",
    body: `<html lang="${route.request().url().slice(-2)}"><title>ModuleNavBar</title><div id="root"></div><script type="module" src="/module-nav-test.js"></script></html>`,
  }));
  page = await open("ko");
}, 60_000);

async function open(lang: "ko" | "en") {
  const opened = await context.newPage();
  await opened.goto(`${server.resolvedUrls!.local[0]}module-nav-test-${lang}`);
  await opened.locator("[data-module-nav-gallery]").waitFor();
  await opened.evaluate(async () => { await document.fonts.ready; });
  return opened;
}

afterAll(async () => {
  await page?.close();
  await context?.close();
  await browser?.close();
  await server?.close();
});

test("ModuleNavBar passes WCAG 2.2 AA axe checks and keeps the active module inline when narrow", async () => {
  for (const experience of ["baseline", "console"] as const) {
    for (const theme of ["light", "dark"] as const) {
      for (const width of [1440, 390]) {
        await page.setViewportSize({ width, height: 900 });
        await page.evaluate(([exp, thm]) => {
          document.documentElement.dataset.experience = exp;
          document.documentElement.dataset.theme = thm;
        }, [experience, theme] as const);

        const scan = await new AxeBuilder({ page })
          .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"])
          .analyze();
        expect(scan.violations, `${experience} ${theme} ${width}px axe violations`).toEqual([]);
      }
    }
  }

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.evaluate(() => {
    document.documentElement.dataset.experience = "console";
    document.documentElement.dataset.theme = "light";
  });

  // In the constrained demo, the trailing active item ("settings") remains inline while excess modules fold into overflow.
  const narrow = page.locator("[data-module-nav-demo='narrow']");
  const activeLink = narrow.locator("a[aria-current='page']");
  await expect.poll(async () => await activeLink.textContent()).toBe(t("shell.link.settings"));

  const moreBtn = narrow.getByRole("button", { name: t("shell.nav.more") });
  const collapsedLinks = await moreBtn.evaluate(button => {
    const panel = document.getElementById(button.getAttribute("aria-controls")!);
    return panel?.hidden ? Array.from(panel.querySelectorAll("a"), link => link.hash) : [];
  });
  expect(collapsedLinks).toContain("#statutory");
  const statutory = narrow.getByRole("link", { name: t("shell.link.statutory") });
  expect(await statutory.isVisible()).toBe(false);
  await moreBtn.click();
  await statutory.waitFor({ state: "visible" });
  const menuLink = narrow.getByRole("link", { name: t("shell.link.payroll") });
  await menuLink.click();
  await expect.poll(async () => await narrow.locator("a[aria-current='page']").textContent()).toBe(t("shell.link.payroll"));
});

test("the inline modules never run under the overflow or past the bar, the current one measured in its stronger weight", async () => {
  // English, where a stronger weight widens a label (Hangul keeps its advance in every weight).
  const en = await open("en");
  try {
    await en.setViewportSize({ width: 1440, height: 900 });
    // Every bar width just short of a fold point, where two or more modules stay inline: a current module measured
    // in the lighter weight runs over there. Half a pixel is the bar's width rounded to whole pixels.
    const overruns = await en.evaluate(async () => {
      document.documentElement.dataset.experience = "console";
      document.documentElement.dataset.theme = "light";
      const frame = () => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const nav = document.querySelector<HTMLElement>("[data-module-nav-demo='full'] nav")!;
      const inline = () => [...nav.querySelectorAll<HTMLElement>(":scope > ul a")];
      nav.style.flex = "none";
      nav.style.width = "4000px";
      await frame();
      const widths = inline().map(link => link.getBoundingClientRect().width);
      const active = inline().findIndex(link => link.getAttribute("aria-current") === "page");
      const reserve = nav.querySelector("[inert]")!.lastElementChild!.getBoundingClientRect().width;
      const folds = widths.flatMap((_, k) => [widths.slice(0, k + 1), [...widths.slice(0, k).filter((_, i) => i !== active), widths[active]!]])
        .filter(shown => shown.length > 1).map(shown => shown.reduce((total, width) => total + width, 0) + reserve);
      const found: string[] = [];
      for (const fold of folds) {
        for (let width = fold - 2; width <= fold + 0.5; width += 0.25) {
          nav.style.width = `${width}px`;
          await frame();
          const bar = nav.getBoundingClientRect();
          const more = nav.querySelector(":scope > div:not([inert])")?.getBoundingClientRect();
          const end = Math.max(...inline().map(link => link.getBoundingClientRect().right));
          const room = more ? more.left : bar.right;
          if (end > room + 0.5 || (more && more.right > bar.right + 0.5)) found.push(`${width}px: links end at ${end}, room ends at ${room}`);
        }
      }
      return found;
    });
    expect(overruns).toEqual([]);
  } finally { await en.close(); }
});
