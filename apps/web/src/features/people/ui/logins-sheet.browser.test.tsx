// SPDX-License-Identifier: LicenseRef-Proprietary
// One-time codes for many people: one press, and what stands on the screen, on paper and after no answer.
import { expect } from "@playwright/test";
import { afterEach, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery | undefined;
afterEach(async () => { await mounted?.close(); mounted = undefined; });

const person = (n: number, over: object = {}) => ({
  employee_id: `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`, account_id: `10000000-0000-4000-8000-${String(n).padStart(12, "0")}`,
  name: `Person ${n}`, employee_number: `E${n}`, org_unit: "Kitchen", sign_in_id: `person${n}@bakery`, otp: `ABCDE-${String(n).padStart(5, "0")}`,
  expires_at: "2027-01-04T09:00:00+09:00", asks_birth_date: true, replaced: false, ...over,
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
      import { configure } from '@console/api';
      import { loadCatalog } from '@console/i18n';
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
      await loadCatalog('en');
      configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => ({ id: 'k' }), create: async () => null } });
      const people = new Map(Array.from({ length: ${count} }, (_, i) => ['00000000-0000-4000-8000-' + String(i + 1).padStart(12, '0'), 'Person ' + (i + 1)]));
      function Page() { const [open, setOpen] = useState(true); return h('main', null, open ? h(LoginsSheet, { people, onClose: () => setOpen(false) }) : 'closed'); }
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(Page)));
    `,
  });
  return mounted.page;
}
type Sent = { key: string; body: { employees: { employee_id: string; sign_in_id?: string }[]; step_up: unknown } };
const sent = () => mounted!.page.evaluate(() => (window as unknown as { sent: Sent[] }).sent);

test("one press gives the codes once, says who got none, and prints one slip a person without the date of birth", async () => {
  const issued = [person(1), person(2), person(3, { asks_birth_date: false, expires_at: "2026-12-29T09:00:00+09:00" })];
  const page = await mount(5, [{ issued, left_out: [
    { employee_id: person(4).employee_id, name: "Person 4", reason: "HAS_ACCESS" }, { employee_id: person(5).employee_id, name: "Person 5", reason: "SIGNED_IN" },
  ] }]);
  await page.locator("#people-logins").click();
  const codes = page.getByRole("dialog", { name: "One-time codes · 3", exact: true });
  await expect(codes).toContainText("The codes are not shown again");
  await expect(codes).toContainText(/works only until .*: Person 3/);
  await expect(codes).toContainText("Holds a role, so invite one by one: Person 4");
  await expect(codes).toContainText("Already signed in: 1");
  const [request] = await sent();
  expect(request!.body.employees).toHaveLength(5);
  expect(request!.body.step_up).toBeTruthy();
  // A stray press beside it does not throw the codes away.
  await page.keyboard.press("Escape");
  await expect(codes).toBeVisible();

  await codes.getByRole("button", { name: "Print" }).click();
  await expect.poll(() => page.evaluate(() => (window as unknown as { printed: number }).printed)).toBe(1);
  await page.emulateMedia({ media: "print" });
  const slips = page.locator("[data-print-only] > section");
  await expect(slips).toHaveCount(3);
  await expect(slips.first()).toBeVisible();
  await expect(codes).toBeHidden();
  await expect(slips.first()).toContainText("ABCDE-00001");
  await expect(slips.first()).toContainText("person1@bakery");
  await expect(slips.first()).toContainText("your date of birth (6 digits)");
  await expect(slips.nth(2)).not.toContainText("date of birth");
  await page.emulateMedia({ media: null });
  await page.evaluate(() => window.dispatchEvent(new Event("afterprint")));
  await expect(slips).toHaveCount(0);

  const saved = page.waitForEvent("download");
  await codes.getByRole("button", { name: "Save as Excel" }).click();
  expect((await saved).suggestedFilename()).toMatch(/^one-time-codes-\d{4}-\d{2}-\d{2}\.xlsx$/);
  await codes.getByRole("button", { name: "Close" }).last().click();
  await expect(page.getByText("closed")).toBeVisible();
});

test("without an answer the next press is a new command, since codes nobody saw are worth nothing", async () => {
  const page = await mount(1, [null, { issued: [person(1)], left_out: [] }]);
  await page.locator("#people-logins").click();
  await expect(page.getByRole("dialog")).toContainText("No answer came back. Press again");
  await page.locator("#people-logins").click();
  await expect.poll(async () => (await sent()).length).toBe(2);
  await expect(page.getByRole("dialog", { name: "One-time codes · 1", exact: true })).toBeVisible();
  const [first, second] = await sent();
  expect(second!.key).not.toBe(first!.key);
});

test("more people than one command takes are refused before the passkey", async () => {
  const page = await mount(1001, []);
  // Focusable though blocked, so it can say why: a forced press, since a blocked one never becomes "enabled".
  await page.locator("#people-logins").click({ force: true });
  await expect(page.getByRole("dialog")).toContainText("At most 1,000 people at once");
  expect(await sent()).toEqual([]);
});
