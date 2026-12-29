// SPDX-License-Identifier: LicenseRef-Proprietary
import type { Page } from "@playwright/test";
import { afterAll, beforeAll, expect, test } from "vitest";
import type { components } from "@console/api/schema";
import { loadCatalog, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { startHarness } from "../../../lib/browser-test";
import { OWN_ECHO_MS } from "../../../lib/freshness";

type Passkey = components["schemas"]["PasskeySummary"];
const key: Passkey = { id: "01980b10-0000-7000-8000-000000000001", label: null, created_at: "2026-10-25T00:00:00Z", last_used_at: null };
const fixture = `
import { createElement as h } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider, useQuery } from '@tanstack/react-query';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { passkeysQuery } from '/apps/web/src/features/account/api.ts';
import { PasskeysCard } from '/apps/web/src/features/account/ui/passkeys-card.tsx';
import { openLive } from '/apps/web/src/lib/live/live.ts';
import '/apps/web/src/app.css';
await loadCatalog('ko');
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: {
  get: async () => ({ id: 'asserted-key' }),
  create: async () => { if (location.hash === '#known') throw new DOMException('', 'InvalidStateError'); return { id: 'created-key' }; },
} });
function Demo() { return h('main', null, h(PasskeysCard, { ops: false, passkeys: useQuery(passkeysQuery) })); }
const client = new QueryClient();
openLive(client, location.origin, options => {
  window.addEventListener('told', () => options.onFrame({ event: 'change', data: { type: 'inbox' } }));
  return { get: () => ({ state: 'live', since: 0, partial: [] }), subscribe: () => () => {}, close() {}, reconnect() {} };
});
createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client }, h(Demo)));
`;
let h: Awaited<ReturnType<typeof startHarness>>;

beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("further-phone", fixture);
  await h.page.route("**/api/v1/auth/passkeys/policy", route => route.fulfill({ json: { label_max_length: 12 } }));
}, 60_000);
afterAll(() => h?.close());

/** The routes a further phone needs: the passkeys on file, the ceremony and the code its owner's passkey makes. */
async function furtherPhone(page: Page, stored: Passkey[]) {
  const proofs: unknown[] = [];
  await page.route("**/api/v1/auth/passkeys", route => route.fulfill({ json: stored }));
  await page.route("**/api/v1/auth/passkey/**", route => {
    if (!route.request().url().endsWith("/enroll-handoff")) return route.fulfill({ json: { ceremony_id: key.id, challenge: { publicKey: {} } } });
    proofs.push(route.request().postDataJSON());
    return route.fulfill({ json: { otp: "ABCD2345", expires_at: "2026-12-28T03:05:00Z", enroll_url: "", poll_token: "" } });
  });
  return proofs;
}

test("another phone gets a code, and the dialog closes once that phone has registered", async () => {
  const { page } = h;
  const stored = [{ ...key }];
  const proofs = await furtherPhone(page, stored);
  await page.goto(h.url);
  await page.getByRole("table").waitFor();
  await page.getByRole("button", { name: t("accounts.phone.add"), exact: true }).click();
  const dialog = page.getByRole("dialog", { name: t("accounts.phone.add") });
  await dialog.getByRole("img", { name: t("common.inviteQrLabel") }).waitFor();
  await dialog.getByText("ABCD2345", { exact: true }).waitFor();
  await dialog.getByText(t("accounts.phone.private"), { exact: true }).waitFor();
  expect(proofs).toEqual([{ step_up: { ceremony_id: key.id, credential: { id: "asserted-key" } } }]);
  stored.push({ ...key, id: "01980b10-0000-7000-8000-000000000002", label: null });
  // Nobody opens a camera, signs in and registers within the echo window of the press that made the code.
  await page.waitForTimeout(OWN_ECHO_MS);
  await dialog.waitFor();
  await page.evaluate(() => window.dispatchEvent(new Event("told")));
  await dialog.waitFor({ state: "detached" });
  const added = { name: t("account.passkey.name", { n: 2 }), at: fmtDateTime(key.created_at) };
  await page.getByText(t("accounts.phone.added", added), { exact: true }).first().waitFor();
}, 30_000);

test("a phone that already holds a passkey says so and offers the code for the other one", async () => {
  const { page } = h;
  const proofs = await furtherPhone(page, [{ ...key }]);
  await page.goto("about:blank");
  await page.goto(`${h.url}#known`);
  await page.getByRole("table").waitFor();
  await page.getByRole("button", { name: t("account.passkey.add"), exact: true }).click();
  const naming = page.getByRole("dialog");
  await naming.getByRole("button", { name: t("account.passkey.add"), exact: true }).click();
  await naming.getByText(t("auth.passkey.exists")).waitFor();
  await naming.getByRole("button", { name: t("accounts.phone.add"), exact: true }).click();
  await page.getByText("ABCD2345", { exact: true }).waitFor();
  expect(proofs).toHaveLength(1);
}, 30_000);
