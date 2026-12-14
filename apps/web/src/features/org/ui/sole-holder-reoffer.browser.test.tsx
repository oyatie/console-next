// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { chromium, expect as browserExpect, type Browser, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, test } from "vitest";
import { browserTestOptimizeDeps } from "../../../lib/browser-test";

// The decision is refused as stale, then the server offers the decision again with new terms.
let server: ViteDevServer, browser: Browser, page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/sole-holder-reoffer-test", logLevel: "error", optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "sole-holder-reoffer-test", enforce: "pre",
      resolveId: id => id === "/sole-holder-reoffer-test.js" ? "\0sole-holder-reoffer-test" : id === "../api/sole-holder" ? "\0stale-decision" : undefined,
      load: id => id === "\0stale-decision" ? `
        import { ApiError } from '@console/api';
        export async function decideSoleHolder() { throw new ApiError(409, 'lifecycle.refuse.stale_version', ''); }
      ` : id === "\0sole-holder-reoffer-test" ? `
        import { createElement as h, useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
        import { loadCatalog } from '@console/i18n';
        import { SoleHolderDecisionCard } from '/apps/web/src/features/org/ui/sole-holder-decision.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        const d = { id: 'c1', code: 'OC-1', kind: 'NEW', status: 'IN_APPROVAL', target: { kind: 'ORG_UNIT', ref: 'u1', label: 'Ops' },
          reason: 'NEW', effectiveDate: '2026-11-08', headcount: 0, siteCount: 0, teamCount: 0, draftedBy: 'u2', draftedByName: 'Kim',
          createdAt: '2026-11-08T03:00:00Z', updatedAt: '2026-11-08T03:00:00Z', proposal: [], approvalSteps: [], settlementItems: [], events: [] };
        const first = { step_id: 's1', expected_version: '17', payload_hash: 'a'.repeat(64), notice_count: 2, review_due_at: '2026-11-09T03:00:00Z' };
        const next = { ...first, expected_version: '18', payload_hash: 'b'.repeat(64), notice_count: 3 };
        function Card() {
          const [offer, setOffer] = useState(first);
          window.reoffer = () => setOffer(next);
          const n = { unit: () => undefined, region: () => undefined, branch: () => undefined };
          return h(SoleHolderDecisionCard, { key: offer.step_id, d, offer, n, onNote: () => {}, onReopen: () => {} });
        }
        createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(Card)));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url !== "/sole-holder-reoffer-test") return next();
        res.setHeader("Content-Type", "text/html");
        res.end('<html lang="ko"><title>Organization exception</title><div id="root"></div><script type="module" src="/sole-holder-reoffer-test.js"></script></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("a decision offered again after a stale refusal asks for the acknowledgement again", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}sole-holder-reoffer-test`);
  await page.getByRole("button", { name: t("orgChange.sole.open"), exact: true }).click();
  const dialog = page.getByRole("dialog", { name: t("orgChange.sole.open"), exact: true });
  const commit = dialog.getByRole("button", { name: new RegExp(t("orgChange.sole.approve")) });
  await dialog.getByRole("checkbox", { name: t("orgChange.sole.acknowledge", { count: 2 }), exact: true }).check();
  await commit.click();
  await browserExpect(dialog).toContainText(t("orgChange.sole.offerChanged"));
  // The refreshed offer sends three notices: nothing the decider confirmed stays ticked.
  await page.evaluate(() => (window as unknown as { reoffer: () => void }).reoffer());
  const again = dialog.getByRole("checkbox", { name: t("orgChange.sole.acknowledge", { count: 3 }), exact: true });
  await browserExpect(again).not.toBeChecked();
  await browserExpect(commit).toBeDisabled();
  await again.check();
  await browserExpect(commit).toBeEnabled();
});
