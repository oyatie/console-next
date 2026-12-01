// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import type { Page } from "@playwright/test";
import { createServer } from "vite";
import { browserTestOptimizeDeps } from "../../lib/browser-test";

/** Real DOM fixture shared by the picker keyboard and overlay regression suites. */
export async function pickerTestServer(name: string, source: string) {
  const entry = `/${name}.js`;
  const virtual = `\0${name}`;
  const server = await createServer({
    // A cold re-optimization mid-test would load React twice.
    optimizeDeps: browserTestOptimizeDeps,
    define: { "process.env.VIRT_ON": "true" },
    resolve: { dedupe: ["react", "react-dom"] },
    configFile: false, cacheDir: `.cache/${name}`, logLevel: "error",
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name,
      resolveId: id => id === entry ? virtual : undefined,
      load: id => id === virtual ? source : undefined,
      configureServer: vite => {
        vite.middlewares.use((req, res, next) => {
          if (req.url?.split("?")[0] !== `/${name}`) return next();
          res.setHeader("Content-Type", "text/html");
          res.end(`<html lang="ko"><title>Pickers</title><div id="root"></div><script type="module" src="${entry}"></script></html>`);
        });
      },
    }],
  });
  await server.listen();
  return server;
}

/**
 * Records what a screen reader speaks from here on: an alert when it is inserted, and new text in a live region that
 * was already in the page. A status region inserted together with its text says nothing.
 */
export async function listen(page: Page) {
  await page.evaluate(() => {
    const live = '[role="alert"], [role="status"], [role="log"], [aria-live="polite"], [aria-live="assertive"]';
    const w = window as unknown as { spoken: string[]; listener?: MutationObserver };
    w.listener?.disconnect();
    w.spoken = [];
    let known = new Set(document.querySelectorAll(live));
    w.listener = new MutationObserver(records => {
      const said = new Set<Element>();
      for (const r of records) {
        for (const node of r.addedNodes) if (node instanceof Element) for (const el of [node, ...node.querySelectorAll('[role="alert"]')]) if (el.matches('[role="alert"]')) said.add(el);
        const region = (r.target instanceof Element ? r.target : r.target.parentElement)?.closest(live);
        if (region && known.has(region)) said.add(region);
      }
      for (const el of said) if (el.isConnected && el.textContent) w.spoken.push(el.textContent);
      known = new Set(document.querySelectorAll(live));
    });
    w.listener.observe(document.body, { childList: true, subtree: true, characterData: true });
  });
  return () => page.evaluate(() => (window as unknown as { spoken: string[] }).spoken);
}
