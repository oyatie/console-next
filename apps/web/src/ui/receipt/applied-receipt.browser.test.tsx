// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { startHarness } from "../../lib/browser-test";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { loadCatalog } from '@console/i18n';
import { Receipt } from '/apps/web/src/ui/receipt/receipt.tsx';
import { receiptAction } from '/apps/web/src/ui/receipt/receipt-action.ts';
import '/apps/web/src/app.css';
await loadCatalog('ko');
const root = createRoot(document.getElementById('root'));
window.show = (message, placement) => root.render(e(Receipt, { state: 'applied', placement, message, onUndo: () => {}, onDismiss: () => {},
  actions: e('a', { href: '#', className: receiptAction }, 'Open the record') }));
window.show('', 'inline');
`;

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => { await loadCatalog("ko"); h = await startHarness("applied-receipt", code); await h.page.goto(h.url); await h.page.waitForFunction(() => "show" in window); }, 60_000);
afterAll(() => h?.close());

const registered = "Registered Nguyen Thi Phuong Thao · employee no. E-000001";
const SHOWN = [390, 1024, 1280].flatMap(width => ["inline", "docked"].flatMap(placement =>
  ["Done", registered, `${registered} · ${"The number was not recorded. ".repeat(6)}`].map(message => ({ width, placement, message }))));
test.each(SHOWN)("the close button ends the first line at $width px ($placement, $message)", async ({ width, placement, message }) => {
  const { page } = h;
  await page.setViewportSize({ width, height: 800 });
  await page.evaluate(([text, where]) => (window as unknown as { show: (...a: string[]) => void }).show(text!, where!), [message, placement]);
  await page.getByText(message.trim(), { exact: true }).waitFor();
  const at = await page.getByRole("button", { name: t("uiReceipt.dismiss"), exact: true }).evaluate(close => {
    const bar = close.parentElement!, box = close.getBoundingClientRect(), edge = bar.getBoundingClientRect(), css = getComputedStyle(bar);
    return { top: box.top - edge.top - parseFloat(css.paddingTop), end: edge.right - box.right - parseFloat(css.paddingRight), sideways: bar.scrollWidth - bar.clientWidth };
  });
  expect(at).toEqual({ top: 0, end: 0, sideways: 0 });
});
