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
      import { createElement as h, StrictMode, Suspense, use, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n'; import '/apps/web/src/app.css';
      import { focusIfLost, focusSoon } from '/apps/web/src/lib/react/announce.ts';
      import { Dialog } from '/apps/web/src/ui/dialog.tsx'; import { Sheet } from '/apps/web/src/ui/sheet/sheet.tsx';
      await loadCatalog('en');
      window.lost = focusIfLost;
      const Wait = ({ on }) => { if (on) use(on); return null; };
      const App = () => {
        const [open, setOpen] = useState('');
        const [pending, setPending] = useState(false);
        const [read, setRead] = useState(null);
        window.wait = setRead;
        const onClose = () => setOpen('');
        window.answer = (next, title) => { setPending(false); setOpen(next); if (title) focusSoon(title); };
        // Longer than React works at one go, so what follows the drawing waits for its next turn.
        for (const end = performance.now() + 10; performance.now() < end;);
        const button = h('button', { onClick: () => setPending(true) }, 'Save');
        return h('main', null, h('h1', { id: 'title', tabIndex: -1 }, 'Staff list'),
          ['sheet', 'dialog', 'drawn'].map(id => h('input', { key: id, id, 'aria-label': id, onKeyDown: e => { if (e.key === 'Enter') setOpen(id); } })),
          h(Suspense, null, h(Wait, { on: read }), h(Sheet, { open: open === 'sheet' || open === 'over', title: 'New person', onClose, pending, consequence: '', actions: button },
            h('input', { 'aria-label': 'Memo', onKeyDown: e => { if (e.key === 'Enter') setOpen('over'); } }))),
          h(Sheet, { open: open === 'over', title: 'Reason', onClose, consequence: '', actions: h('button', null, 'Send') }, h('input', { 'aria-label': 'Why' })),
          open === 'drawn' && h(Dialog, { open: true, title: 'New person', onClose }, h('input', { 'aria-label': 'Memo' }), button),
          h(Dialog, { open: open === 'dialog', title: 'New person', onClose }, h('input', { 'aria-label': 'Memo' }), button),
          h(Dialog, { open: open === 'receipt', title: 'Saved', onClose }, h('button', { onClick: onClose }, 'Done')));
      };
      createRoot(document.getElementById('root')).render(location.hash === '#strict' ? h(StrictMode, null, h(App)) : h(App));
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
const load = async (hash = "") => {
  await mounted.page.evaluate(to => { location.hash = to; }, hash);
  await mounted.page.reload();
};
beforeEach(() => load());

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

/** Presses the receipt's button once the receipt has the focus. */
const done = async () => {
  const receipt = mounted.page.getByRole("dialog", { name: "Saved" });
  await expect.poll(() => receipt.evaluate(dialog => dialog.contains(document.activeElement))).toBe(true);
  await receipt.getByRole("button", { name: "Done" }).click();
  await expect(receipt).toHaveCount(0);
};

for (const [hash, how] of [["", ""], ["strict", ", also in StrictMode"]] as const)
  test(`a receipt that takes the place of its form has the focus and gives it back to where the form was opened from${how}`, async () => {
    await load(hash);
    await save("sheet", "receipt");
    await done();
    await expect(mounted.page.getByLabel("sheet")).toBeFocused();
  });

test("a receipt that takes the place of two sheets gives the focus back to where the first was opened from", async () => {
  const { page } = mounted;
  await page.getByLabel("sheet").press("Enter");
  await page.getByLabel("Memo").press("Enter");
  await page.getByLabel("Why").click();
  await page.evaluate(() => (window as unknown as { answer: (to: string) => void }).answer("receipt"));
  await done();
  await expect(page.getByLabel("sheet")).toBeFocused();
});

test("a page that asks for the focus as a receipt closes gets it", async () => {
  await save("sheet", "receipt");
  await mounted.page.evaluate(() => {
    const page = window as unknown as { answer: (to: string) => void; lost: (id: string) => void };
    page.answer("");
    page.lost("title");
  });
  await expect(mounted.page.getByRole("heading", { name: "Staff list" })).toBeFocused();
});

test("what has taken the focus before the page is free keeps it", async () => {
  await mounted.page.evaluate(() => document.addEventListener("react-aria-focus-scope-restore", () => requestAnimationFrame(() => {
    for (const held of document.querySelectorAll<HTMLElement>("[inert]")) held.inert = false;
    document.getElementById("title")!.focus();
  }), { capture: true, once: true }));
  await save("sheet");
  await mounted.page.waitForTimeout(300);
  await expect(mounted.page.getByRole("heading", { name: "Staff list" })).toBeFocused();
});

test("a sheet that was hidden while its page waited gives the focus back past a list that closed in it", async () => {
  const { page } = mounted;
  await page.getByLabel("sheet").press("Enter");
  await expect(page.getByLabel("Memo")).toBeVisible();
  // React Aria may give the focus back as the sheet is hidden, and then nothing later can spoil it: here it never does.
  await page.evaluate(() => {
    const none = (event: Event) => event.stopImmediatePropagation();
    window.addEventListener("react-aria-focus-scope-restore", none, true);
    const own = Object.assign(window as unknown as { wait: (read: unknown) => void }, { heard: () => window.removeEventListener("react-aria-focus-scope-restore", none, true) });
    own.wait(new Promise(() => undefined));
  });
  await expect(page.getByLabel("Memo")).toBeHidden();
  await page.evaluate(() => (window as unknown as { wait: (read: unknown) => void }).wait(null));
  await expect(page.getByLabel("Memo")).toBeVisible();
  await page.evaluate(() => (window as unknown as { heard: () => void }).heard());
  await page.getByLabel("Memo").dispatchEvent("react-aria-focus-scope-restore");
  await page.getByLabel("Memo").click();
  await page.evaluate(() => (window as unknown as { answer: (to: string) => void }).answer(""));
  await expect(page.getByLabel("sheet")).toBeFocused();
});
