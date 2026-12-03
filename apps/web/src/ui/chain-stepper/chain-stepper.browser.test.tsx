// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, type Browser, type Page } from "../../lib/browser-test";

let server: ViteDevServer;
const browsers: Browser[] = [];
const pages = new Map<string, Page>();
const engines = [browserEngine()];
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/chain-stepper-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), dirname(realpathSync("node_modules/pretendard"))] } },
    plugins: [{
      name: "chain-stepper-test",
      resolveId: id => id === "/chain-stepper-test.js" ? "\0chain-stepper-test" : undefined,
      load: id => id === "\0chain-stepper-test" ? `
        import React from 'react';
        import { createRoot } from 'react-dom/client';
        import { loadCatalog } from '@console/i18n';
        import '/apps/web/src/app.css';
        import '/apps/web/src/gallery/gallery.css';
        await loadCatalog('ko');
        const { ChainStepper } = await import('/apps/web/src/ui/chain-stepper/chain-stepper.tsx');
        const { default: Gallery } = await import('/apps/web/src/ui/chain-stepper/chain-stepper.gallery.tsx');
        // The same chain with its current step one further on: what a live update does to a chain on screen.
        const chain = at => ['신고', '인사 확인', '본사 확인', '정산 준비'].map((who, i) => ({ key: String(i), who, state: i < at ? 'done' : i === at ? 'current' : 'waiting', meta: i < at ? '10/1 09:12' : i === at ? '다른 담당자' : undefined }));
        createRoot(document.getElementById('root')).render(React.createElement(React.Fragment, null, React.createElement(Gallery), React.createElement(ChainStepper, { label: '이름 너비 확인', steps: [{ key: 'name', who: '홍길동 · 인사운영 담당자', state: 'waiting' }] }), React.createElement(ChainStepper, { label: '현재 단계 2', steps: chain(1) }), React.createElement(ChainStepper, { label: '현재 단계 3', steps: chain(2) })));
      ` : undefined,
    }],
  });
  await server.listen();
  for (const browserType of engines) {
    const browser = await browserType.launch();
    browsers.push(browser);
    const page = await browser.newPage();
    pages.set(browserType.name(), page);
    await page.route("**/chain-stepper-test", route => route.fulfill({ contentType: "text/html", body: '<html lang="ko"><title>Chain stepper</title><div id="root"></div><script type="module" src="/chain-stepper-test.js"></script></html>' }));
    await page.goto(`${server.resolvedUrls!.local[0]}chain-stepper-test`);
    await page.getByRole("list", { name: t("uiChainStepper.label"), exact: true }).nth(1).waitFor();
    await page.evaluate(async () => { await document.fonts.ready; });
  }
}, 60_000);
afterAll(async () => { await Promise.all(browsers.map(browser => browser.close())); await server?.close(); });

for (const engine of engines) {
  test(`${engine.name()}: a complete rejection note wraps within a narrow approval chain`, async () => {
    const page = pages.get(engine.name())!;
    const chain = page.getByRole("list", { name: t("uiChainStepper.label"), exact: true }).nth(1);
    await element(chain).toContainText(t("orgChange.decide.reject.example"));
    for (const width of [1280, 390]) for (const theme of ["light", "dark"]) {
      await page.setViewportSize({ width, height: 844 });
      await page.evaluate(theme => { document.documentElement.dataset.theme = theme; }, theme);
      const name = page.getByRole("list", { name: "이름 너비 확인", exact: true }).getByRole("listitem");
      expect(await name.evaluate(el => {
        const who = el.children[1]!;
        return who.getBoundingClientRect().height <= parseFloat(getComputedStyle(who).lineHeight) + 1;
      }), `name stays on one line at ${width}px/${theme}`).toBe(true);
      expect(await chain.evaluate(el => ({
        page: document.scrollingElement!.scrollWidth - innerWidth,
        chain: el.scrollWidth - el.clientWidth,
        rows: Array.from(el.children, row => row.scrollWidth - row.clientWidth),
      })), `${width}px/${theme}`).toEqual({ page: 0, chain: 0, rows: [0, 0] });
    }
  });

  // A live update moves the current step on while someone reads the chain: the highlight goes with it, and no step's
  // number or name moves, since the reader would lose their place.
  test(`${engine.name()}: moving the current step on moves no step's number or name`, async () => {
    const page = pages.get(engine.name())!;
    await page.evaluate(() => { document.documentElement.dataset.experience = "console"; });
    try {
      for (const width of [1280, 390]) {
        await page.setViewportSize({ width, height: 844 });
        const drawn = (label: string) => page.getByRole("list", { name: label, exact: true }).evaluate(chain => {
          const top = chain.getBoundingClientRect().top;
          const current = chain.querySelector("[aria-current=step]")!;
          return {
            highlighted: getComputedStyle(current).backgroundColor !== getComputedStyle(chain).backgroundColor,
            overflow: chain.scrollWidth - chain.clientWidth,
            steps: Array.from(chain.children, row => Array.from(row.children).slice(0, 2).map(el => {
              const r = el.getBoundingClientRect();
              return `${Math.round(r.x)},${Math.round(r.y - top)} h${Math.round(r.height)}`;
            }).join(" ")),
          };
        });
        const before = await drawn("현재 단계 2");
        expect(before, `${width}px`).toMatchObject({ highlighted: true, overflow: 0 });
        expect(await drawn("현재 단계 3"), `${width}px`).toEqual(before);
      }
    } finally {
      await page.evaluate(() => { delete document.documentElement.dataset.experience; });
    }
  });
}
