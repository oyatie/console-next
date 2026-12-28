// SPDX-License-Identifier: LicenseRef-Proprietary
// Sign-in codes for many people: one press, and what stands on the screen, on paper and after no answer.
import { expect } from "@playwright/test";
import { afterEach, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery | undefined;
afterEach(async () => { await mounted?.close(); mounted = undefined; });

const person = (n: number, over: object = {}) => ({
  employee_id: `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`, account_id: `10000000-0000-4000-8000-${String(n).padStart(12, "0")}`,
  name: `Person ${n}`, employee_number: `E${n}`, workplace: "Main site", org_unit: "Kitchen", sign_in_id: `person${n}@bakery`, otp: `ABCDE-${String(n).padStart(5, "0")}`,
  expires_at: "2027-01-04T09:00:00+09:00", asks_birth_date: true, starts_at: null, replaced: false, ...over,
});

/** The sheet for `count` people, whose command gets `answers` in turn (null: no answer at all). */
async function mount(count: number, answers: (object | null)[]) {
  mounted = await mountBrowserModule({
    slug: "logins-sheet-test", lang: "en", readySelector: '[role="dialog"]',
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { configure } from '@console/api';
      import { i18n, loadCatalog } from '@console/i18n';
      import { LoginsSheet } from '/apps/web/src/features/people/ui/logins-sheet.tsx';
      const answers = ${JSON.stringify(answers)};
      window.sent = []; window.printed = 0; window.print = () => { window.printed++; };
      window.fetch = async (input, init) => {
        const request = new Request(input, init), path = new URL(request.url).pathname;
        if (path.endsWith('/login/start')) return Response.json({ ceremony_id: 'c', expires_at: new Date(Date.now() + 6e4).toISOString(), challenge: { publicKey: { challenge: 'AA' } } });
        window.sent.push({ key: request.headers.get('idempotency-key'), body: await request.json() });
        const answer = answers.shift();
        return answer ? Response.json(answer) : new Response('{}', { status: 500 });
      };
      i18n.set('en');
      await loadCatalog('en');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => ({ id: 'k' }), create: async () => null } });
      const people = new Map(Array.from({ length: ${count} }, (_, i) => ['00000000-0000-4000-8000-' + String(i + 1).padStart(12, '0'), 'Person ' + (i + 1)]));
      function Page() { const [open, setOpen] = useState(true); return h('main', null, open ? h(LoginsSheet, { people, onClose: () => setOpen(false) }) : 'closed'); }
      const router = createRouter({ routeTree: createRootRoute({ component: Page }), history: createMemoryHistory({ initialEntries: ['/'] }) });
      await router.load();
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router })));
    `,
  });
  return mounted.page;
}
type Sent = { key: string; body: { renew?: string; employees: { employee_id: string; sign_in_id?: string }[]; step_up: unknown } };
const sent = () => mounted!.page.evaluate(() => (window as unknown as { sent: Sent[] }).sent);

test("one press gives the codes once, says who got none, and prints one slip a person without the date of birth", async () => {
  const issued = [person(1), person(2, { org_unit: "Bar" }), person(3, { asks_birth_date: false, expires_at: "2026-12-29T09:00:00+09:00" }), person(6, { asks_birth_date: false, starts_at: "2027-01-04T00:00:00+09:00", expires_at: "2027-01-05T00:00:00+09:00" })];
  const page = await mount(6, [{ issued, left_out: [
    { employee_id: person(4).employee_id, name: "Person 4", reason: "HAS_ACCESS" }, { employee_id: person(5).employee_id, name: "Person 5", employee_number: "E5", reason: "SIGNED_IN", account_id: person(5).account_id, signed_in_at: "2026-12-28T09:05:00+09:00" },
  ] }]);
  await page.locator("#people-logins").click();
  const codes = page.getByRole("dialog", { name: "Sign-in codes · 4", exact: true });
  await expect(codes).toContainText("The codes are not shown again");
  await expect(codes).toContainText(/until 12\/29\/2026.*Person 3No date of birth, until 01\/05\/2027.*Person 6/);
  await expect(codes).toContainText("Holds a role, invite one by onePerson 4");
  // When each first sign-in was, with the way to end a stranger's: in a tab of its own, so the codes stay.
  await codes.getByText("Already signed in").first().click();
  const signedIn = codes.getByRole("row").filter({ hasText: "Person 5 · E5" });
  await expect(signedIn).toContainText("2026");
  await expect(signedIn.getByRole("link", { name: "Open account" })).toHaveAttribute("href", new RegExp(`view=accounts&sel=${person(5).account_id}`));
  await expect(signedIn.getByRole("link", { name: "Open account" })).toHaveAttribute("target", "_blank");
  const [request] = await sent();
  expect(request!.body.employees).toHaveLength(6);
  expect(request!.body.step_up).toBeTruthy();
  expect(request!.body.renew).toBeUndefined();
  // A stray press beside it does not throw the codes away.
  await page.keyboard.press("Escape");
  await expect(codes).toBeVisible();

  await codes.getByRole("button", { name: "Print" }).click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { printed: number }).printed)).toBe(1);
  await page.emulateMedia({ media: "print" });
  const slips = page.locator("[data-print-only] article");
  await expect(slips).toHaveCount(4);
  // A pile for each team, each from a new sheet of paper on.
  const piles = page.locator("[data-print-only] > section");
  await expect(piles.locator("h2")).toHaveText(["Main site · Bar · 1 person", "Main site · Kitchen · 3 people"]);
  await expect(piles.last()).toHaveCSS("break-before", "page");
  await expect(slips.first()).toBeVisible();
  await expect(codes).toBeHidden();
  await expect(slips.nth(1)).toContainText("ABCDE-00001");
  await expect(slips.nth(1)).toContainText("person1@bakery");
  await expect(slips.nth(1)).toContainText("your date of birth (6 digits)");
  await expect(slips.nth(1)).not.toContainText("Works from");
  await expect(slips.nth(2)).not.toContainText("date of birth");
  await expect(slips.nth(3)).toContainText(/Works from.*01\/04\/2027/);
  await page.emulateMedia({ media: null });
  await page.evaluate(() => window.dispatchEvent(new Event("afterprint")));
  await expect(slips).toHaveCount(0);

  await codes.getByRole("button", { name: "Close" }).last().click();
  await expect(page.getByText("closed")).toBeVisible();
});

test("whoever holds a code is left out with a number, and renewing says how many slips stop working", async () => {
  const kept = (n: number) => ({ employee_id: person(n).employee_id, name: `Person ${n}`, reason: "HAS_CODE" });
  const page = await mount(3, [{ issued: [person(1)], left_out: [kept(2), kept(3)] }, { issued: [person(2, { replaced: true })], left_out: [{ ...kept(3), reason: "LEFT" }] }]);
  await page.locator("#people-logins").click();
  await expect(page.getByRole("dialog")).toContainText("Left out, already have a code2");
  await page.getByRole("button", { name: "End 2 slips and issue new codes" }).click();
  // Beside the code already on the screen, which is shown nowhere else.
  const codes = page.getByRole("dialog", { name: "Sign-in codes · 2", exact: true });
  await expect(codes).toContainText("Left the companyPerson 3");
  await expect(codes).not.toContainText("already have a code");
  const [, renewal] = await sent();
  expect(renewal!.body).toMatchObject({ renew: "ALL", employees: [{ employee_id: person(2).employee_id }, { employee_id: person(3).employee_id }] });
});

test("without an answer the next press is a new command, since codes nobody saw are worth nothing", async () => {
  const page = await mount(1, [null, { issued: [person(1)], left_out: [] }]);
  await page.locator("#people-logins").click();
  await expect(page.getByRole("dialog")).toContainText("No answer came back. Press again");
  await page.locator("#people-logins").click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  await expect(page.getByRole("dialog", { name: "Sign-in codes · 1", exact: true })).toBeVisible();
  const [first, second] = await sent();
  expect(second!.key).not.toBe(first!.key);
  expect([first!.body.renew, second!.body.renew], "only the codes nobody saw end").toEqual([undefined, "UNANSWERED"]);
});

test("more people than one command takes are refused before the passkey", async () => {
  const page = await mount(1001, []);
  // Focusable though blocked, so it can say why: a forced press, since a blocked one never becomes "enabled".
  await page.locator("#people-logins").click({ force: true });
  await expect(page.getByRole("dialog")).toContainText("At most 1,000 people at once");
  expect(await sent()).toEqual([]);
});
