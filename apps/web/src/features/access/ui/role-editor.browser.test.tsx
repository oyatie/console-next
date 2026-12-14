// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

// The new-role page draws a pending frame until the catalog lands, then the editor's own frame: the access tabs' reads
// that the first frame started must not be cancelled and sent again by the second (the route-load lab's N+1).
let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "role-editor-reads-test",
    readySelector: '[data-pattern="wizard"]',
    viewport: { width: 1440, height: 900 },
    moduleCode: `
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createRouter, createRootRoute, createMemoryHistory, RouterProvider } from '@tanstack/react-router';
      import { configure } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import '/apps/web/src/app.css';
      const reads = window.readLog = [];
      const answers = {
        '/api/v1/access/catalog': { domains: [{ domain: 'hr_basic', grantable: true, levels: ['view'], operations: [] }], levels: ['view'], scope_kinds: [], reason_domain: 'role_change' },
        '/api/v1/access/me': { phase: 'SETUP', is_ops: true, entries: [] },
        '/api/v1/access/roles': [],
        '/api/v1/access/grants': [],
        '/api/v1/access/ops': { account_id: 'ops-1' },
        '/api/v1/onboarding/modules': [],
        '/api/v1/reason-codes': [],
      };
      window.fetch = async (input, init) => {
        const request = input instanceof Request ? input : new Request(input, init);
        const path = new URL(request.url).pathname;
        const read = { path, aborted: false };
        reads.push(read);
        request.signal.addEventListener('abort', () => { read.aborted = true; });
        // The catalog lands while the tabs' reads are still out.
        await new Promise(done => setTimeout(done, path === '/api/v1/access/catalog' ? 50 : 600));
        return new Response(JSON.stringify(answers[path] ?? {}), { status: 200, headers: { 'content-type': 'application/json' } });
      };
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      const { RoleEditorPage } = await import('/apps/web/src/features/access/ui/role-editor.tsx');
      const root = createRootRoute({ component: () => h(RoleEditorPage, {}) });
      const router = createRouter({ routeTree: root, history: createMemoryHistory({ initialEntries: ['/access/roles/new'] }) });
      const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client }, h(RouterProvider, { router })));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test("the access tabs' reads go out once across the new-role page's pending and editor frames", async () => {
  const { page } = mounted;
  await page.getByRole("textbox", { name: new RegExp(`^${t("access.role.name")}`) }).waitFor();
  await page.waitForTimeout(1_000);
  const reads = await page.evaluate(() => (window as unknown as { readLog: { path: string; aborted: boolean }[] }).readLog);
  for (const path of ["/api/v1/access/grants", "/api/v1/access/ops"]) {
    expect(reads.filter(read => read.path === path), path).toEqual([{ path, aborted: false }]);
  }
}, 60_000);
