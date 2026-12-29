// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { startHarness } from "../../../lib/browser-test";

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("facts-form", `
    import { createElement } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { configure } from '@console/api';
    import { loadCatalog } from '@console/i18n';
    import { FactsForm } from '/apps/web/src/features/people/ui/facts-form.tsx';
    import { bindAnnouncer } from '/apps/web/src/lib/react/announce.ts';
    import '/apps/web/src/app.css';
    window.said = []; bindAnnouncer((text) => window.said.push(text));
    await loadCatalog('ko'); configure({ baseUrl: location.origin });
    const f = { employee_id: 'e-1', birth_date: null, work_email: null, id_type: null, updated_at: '2026-10-21T00:00:00Z', pending_employment: null,
      employment: { employment_type: 'REGULAR', probation_state: 'NONE', base_pay_won: 3000000, pay_unit: null } };
    createRoot(document.getElementById('root')).render(createElement(QueryClientProvider, { client: new QueryClient() },
      createElement(FactsForm, { f, name: 'Synthetic', employeeStatus: 'ACTIVE', refetch: () => {}, onClose: () => {} })));
  `);
}, 60_000);
afterAll(async () => { await h?.close(); });

test("a base pay clicked into on the card is typed over, and one far above the recorded one is asked about", async () => {
  const { page, url } = h;
  const sent: unknown[] = [];
  await page.route("**/api/v1/employees/e-1/**", (route) => { sent.push(route.request().postDataJSON()); return route.fulfill({ json: {} }); });
  await page.goto(url);
  const pay = page.getByRole("textbox", { name: t("facts.basePay") });
  const question = page.getByText(t("uiField.farAbove", { now: t("format.krw", { amount: 3_000_000 }), typed: t("format.krw", { amount: 28_000_000 }) }), { exact: true });
  const recorded = page.getByText(t("uiField.recorded", { value: t("format.krw", { amount: 3_000_000 }) }), { exact: true });
  await element(recorded).toBeVisible();
  await pay.click();
  await page.keyboard.type("280000000");
  await page.keyboard.press("Backspace");
  await element(question).toBeVisible();
  // The question names the recorded amount itself, and it is spoken when it appears, not at each key after it.
  await element(recorded).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { said: string[] }).said)).toEqual([await question.textContent()]);
  await page.getByRole("radio", { name: t("enum.payUnit.MONTHLY") }).press("Space");
  await element(pay).toHaveValue("28,000,000");
  await pay.click();
  await page.keyboard.type("2800000");
  await element(question).toHaveCount(0);
  await page.getByRole("button", { name: t("facts.edit.save") }).click();
  await element.poll(() => sent.length).toBe(1);
  expect(JSON.stringify(sent[0])).toContain('base_pay_won","value":2800000}');
});
