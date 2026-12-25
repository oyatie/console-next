// SPDX-License-Identifier: LicenseRef-Proprietary
// A save that closes a sheet or a dialog gives the focus back to what it was opened from, also when React gets its next turn late.
import { expect } from "@playwright/test";
import { afterAll, beforeAll, beforeEach, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "sheet-focus-test", lang: "en", readySelector: "#sheet",
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n'; import '/apps/web/src/app.css';
      import { focusSoon } from '/apps/web/src/lib/react/announce.ts';
      import { Dialog } from '/apps/web/src/ui/dialog.tsx'; import { Sheet } from '/apps/web/src/ui/sheet/sheet.tsx';
      await loadCatalog('en');
      const App = () => {
        const [open, setOpen] = useState('');
        const [pending, setPending] = useState(false);
        const onClose = () => setOpen('');
        window.answer = (next, title) => { setPending(false); setOpen(next); if (title) focusSoon(title); };
        // Longer than React works at one go, so what follows the drawing waits for its next turn.
        for (const end = performance.now() + 10; performance.now() < end;);
        const button = h('button', { onClick: () => setPending(true) }, 'Save');
        return h('main', null, h('h1', { id: 'title', tabIndex: -1 }, 'Staff list'),
          ['sheet', 'dialog', 'drawn'].map(id => h('input', { key: id, id, 'aria-label': id, onKeyDown: e => { if (e.key === 'Enter') setOpen(id); } })),
          h(Sheet, { open: open === 'sheet' || open === 'over', title: 'New person', onClose, pending, consequence: '', actions: button },
            h('input', { 'aria-label': 'Memo', onKeyDown: e => { if (e.key === 'Enter') setOpen('over'); } })),
          h(Sheet, { open: open === 'over', title: 'Reason', onClose, consequence: '', actions: h('button', null, 'Send') }, h('input', { 'aria-label': 'Why' })),
          open === 'drawn' && h(Dialog, { open: true, title: 'New person', onClose }, h('input', { 'aria-label': 'Memo' }), button),
          h(Dialog, { open: open === 'dialog', title: 'New person', onClose }, h('input', { 'aria-label': 'Memo' }), button),
          h(Dialog, { open: open === 'receipt', title: 'Saved', onClose }, h('button', { onClick: onClose }, 'Done')));
      };
      createRoot(document.getElementById('root')).render(h(App));
    `,
  });
  mounted.page.setDefaultTimeout(4_000);
  // React asks for its next turn with a message to itself: on a busy machine frames come before it, and here they always do.
  await mounted.page.addInitScript(() => {
    const now = MessagePort.prototype.postMessage;
    MessagePort.prototype.postMessage = function (this: MessagePort, message: unknown) {
      if (window.event?.type === "message") setTimeout(() => now.call(this, message, []), 80);
      else now.call(this, message, []);
    };
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });
beforeEach(() => mounted.page.reload());

/** Opens the form from the field named so, sends it, and answers: the form goes, and `next` opens or `title` takes the focus. */
const save = async (from: "sheet" | "dialog" | "drawn", next = "", title = "") => {
  const { page } = mounted;
  await page.getByLabel(from).press("Enter");
  await page.getByLabel("Memo").click();
  await page.getByRole("button", { name: "Save" }).click();
  await page.evaluate(([to, id]) => (window as unknown as { answer: (...to: string[]) => void }).answer(to, id), [next, title] as const);
  await expect(page.getByLabel("Memo")).toHaveCount(0);
};

for (const [from, what] of Object.entries({ sheet: "sheet", dialog: "dialog that stays mounted", drawn: "dialog drawn only while it is open" }) as ["sheet" | "dialog" | "drawn", string][])
  test(`a save that closes a ${what} gives the focus back to the field it was opened from`, async () => {
    await save(from);
    await expect(mounted.page.getByLabel(from)).toBeFocused();
  });

test("a save that closes a sheet over another one gives the focus back to the field in that one", async () => {
  const { page } = mounted;
  await page.getByLabel("sheet").press("Enter");
  await page.getByLabel("Memo").press("Enter");
  await page.getByLabel("Why").click();
  await page.evaluate(() => (window as unknown as { answer: (to: string) => void }).answer("sheet"));
  await expect(page.getByLabel("Why")).toHaveCount(0);
  await expect(page.getByLabel("Memo")).toBeFocused();
});

test("a page that moves the focus itself after the save gets it", async () => {
  await save("sheet", "", "title");
  await expect(mounted.page.getByRole("heading", { name: "Staff list" })).toBeFocused();
});

test("a save that opens the next dialog leaves the focus there, and that one gives it back to where the form was opened from", async () => {
  await save("sheet", "receipt");
  const next = mounted.page.getByRole("dialog", { name: "Saved" });
  await expect.poll(() => next.evaluate(dialog => dialog.contains(document.activeElement))).toBe(true);
  await next.getByRole("button", { name: "Done" }).click();
  await expect(next).toHaveCount(0);
  await expect(mounted.page.getByLabel("sheet")).toBeFocused();
});

test("what has taken the focus before the page is free keeps it", async () => {
  await mounted.page.evaluate(() => document.addEventListener("react-aria-focus-scope-restore", () => requestAnimationFrame(() => {
    for (const held of document.querySelectorAll<HTMLElement>("[inert]")) held.inert = false;
    document.getElementById("title")!.focus();
  }), true));
  await save("sheet");
  await mounted.page.waitForTimeout(300);
  await expect(mounted.page.getByRole("heading", { name: "Staff list" })).toBeFocused();
});
