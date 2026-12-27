// SPDX-License-Identifier: LicenseRef-Proprietary
// The ready-made leader's role: picked once, it brings the person's own team and no end date, and is added with the grant.
import { expect } from "@playwright/test";
import { afterEach, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery | undefined;
afterEach(async () => { await mounted?.close(); mounted = undefined; });

const TEAM = "00000000-0000-4000-8000-000000000001";
async function mount(roles: object[]) {
  mounted = await mountBrowserModule({
    slug: "grant-leader-test", lang: "en", readySelector: '[role="dialog"]',
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { configure } from '@console/api';
      import { loadCatalog } from '@console/i18n';
      import { GrantSheet } from '/apps/web/src/features/access/ui/grant-sheet.tsx';
      const roles = ${JSON.stringify(roles)};
      const team = { kind: 'TEAM', id: '${TEAM}', name: 'Kitchen', headcount: 6, children: [] };
      const tree = { entities: [{ kind: 'LEGAL_ENTITY', id: 'e', name: 'Synthetic Bakery', headcount: 9, children: [{ kind: 'WORKPLACE', id: 'w', name: 'Shop', headcount: 9, children: [team] }] }] };
      window.sent = [];
      window.fetch = async (input, init) => {
        const request = new Request(input, init), path = new URL(request.url).pathname;
        if (request.method === 'POST') {
          const body = await request.json();
          window.sent.push({ path, body });
          return path.endsWith('/access/roles')
            ? Response.json({ id: 'new-role', status: 'ACTIVE', version: 1, holder_count: 0, ...body }, { status: 201 })
            : Response.json({ error: { code: 'stop_here', message: 'stop' } }, { status: 422 });
        }
        if (path.endsWith('/access/roles')) return Response.json(roles);
        if (path.endsWith('/org-structure')) return Response.json(tree);
        if (path.endsWith('/employees/person')) return Response.json({ employee: { id: 'person', org_unit_id: '${TEAM}' } });
        return Response.json({ items: [] });
      };
      await loadCatalog('en');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => ({ id: 'k' }), create: async () => null } });
      const kinds = ['TENANT', 'LEGAL_ENTITY', 'WORKPLACE', 'DEPARTMENT'].map(kind => ({ kind, enforceable: true, descendants_only: true }));
      const account = { id: 'account', display_name: 'Synthetic Leader', employee_id: 'person', employee_name: 'Synthetic Leader', has_passkey: true, roles: [], branch_ids: [] };
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
        h(GrantSheet, { account, me: 'me', ops: 'ops', cat: { domains: [], levels: [], scope_kinds: kinds, reason_domain: 'role_change' }, roles, setup: true, onClose() {}, onGranted() {} })));
    `,
  });
  return mounted.page;
}
const sent = () => mounted!.page.evaluate(() => (window as unknown as { sent: { path: string; body: Record<string, unknown> }[] }).sent);

test("picking the ready-made role fills the team and the open end; the role is added with the grant", async () => {
  const page = await mount([]);
  await page.getByRole("button", { name: / Role$/ }).click();
  await page.getByRole("option", { name: /^Team leader/ }).click();
  const line = page.getByRole("group", { name: "Grant 1" });
  await expect(line).toContainText("Kitchen");
  await expect(line.getByRole("button", { name: "No end date" })).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: /^Confirm with passkey/ }).click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  const [role, preview] = await sent();
  expect(role).toMatchObject({ path: "/api/v1/access/roles", body: { name_ko: "Team leader", lines: [
    { domain: "hr_basic", levels: ["view"] }, { domain: "attendance", levels: ["view", "approve"] }, { domain: "leave", levels: ["approve"] },
  ] } });
  expect(preview!.body.operations).toEqual([{ op: "grant", account_id: "account", role_id: "new-role", scope: { kind: "DEPARTMENT", node_id: TEAM, include_descendants: true }, valid_to: null, effective_in_setup: true }]);
});

test("a company's own role of that name is used as it is, and only once in the list", async () => {
  const page = await mount([{ id: "own", name_ko: "Team leader", status: "ACTIVE", version: 3, holder_count: 1, lines: [{ domain: "hr_basic", levels: ["view"] }] }]);
  await page.getByRole("button", { name: / Role$/ }).click();
  await expect(page.getByRole("option")).toHaveCount(1);
  await page.getByRole("option").click();
  await page.getByRole("button", { name: /^Confirm with passkey/ }).click();
  await expect.poll(async () => (await sent()).length).toBe(1);
  expect((await sent())[0]!.body.operations).toMatchObject([{ role_id: "own", valid_to: null }]);
});
