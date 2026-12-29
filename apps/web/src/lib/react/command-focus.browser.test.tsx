// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as element, type Page } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "command-focus-test",
    readySelector: "h2",
    // A save beside another field; its answer closes the dialog, if one is open, and moves the focus to the heading, at
    // once or with what is drawn after it.
    moduleCode: `
      import { createElement as h, useEffect, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
      import { ApiError } from '@console/api'; import { loadCatalog } from '@console/i18n';
      import { useCommand } from '/apps/web/src/lib/react/command.ts'; import { CommandError } from '/apps/web/src/lib/react/command-error.tsx';
      import { focusIfLost, focusSoon } from '/apps/web/src/lib/react/announce.ts';
      import { Composer } from '/apps/web/src/ui/composer/composer.tsx'; import { Field, TextInput } from '/apps/web/src/ui/field/field.tsx';
      await loadCatalog('ko');
      // A side form: nothing in it takes a key while it is sent. One refusal marks a field, another only says why.
      const Side = ({ onClose }) => {
        const [name, setName] = useState('');
        const save = useCommand({ run: (_, key) => new Promise((done, refuse) => { window.refuse = (code, status = 409) => refuse(new ApiError(status, code, '', [], undefined, true, [], { requestKey: key })); }) });
        return h(Composer, { open: true, title: 'Side form', action: { kind: 'appointment', mode: 'schedule' }, commitId: 'send', pending: save.isPending, onClose, onSubmit: () => save.mutate(), notice: h(CommandError, { error: save.error }) },
          h(Field, { label: 'First', required: false }, p => h(TextInput, p)),
          h(Field, { label: 'Name', required: true, error: save.error?.code === 'taken' ? 'Taken' : undefined }, p => h(TextInput, { ...p, value: name, onChange: e => setName(e.target.value) })));
      };
      const App = () => {
        const [side, setSide] = useState(false);
        const [dialog, setDialog] = useState(false), [said, setSaid] = useState('');
        const save = useCommand({ run: (_, key) => new Promise((done, refuse) => { window.answer = done; window.refuse = code => refuse(new ApiError(code === 'forbidden' ? 403 : 422, code, '', [], undefined, true, [], { requestKey: key, errors: code === 'forbidden' ? [] : [{ field: 'memo', code: 'required' }] })); }), onSuccess: out => { setDialog(false); setSaid(out); if (out === 'Saved') focusSoon('done'); } });
        useEffect(() => said === 'Read again' ? focusIfLost('done') : undefined, [said]);
        return h('main', null, h('h2', { id: 'done', tabIndex: -1 }, 'Record'), h('p', { role: 'status' }, said), h(CommandError, { error: save.error, focusOnRefusal: true }),
          h('button', { onClick: () => save.mutate() }, 'Save'), h('button', { onClick: () => setDialog(true) }, 'Open'), h('button', { onClick: () => setSide(true) }, 'Side'), side && h(Side, { onClose: () => setSide(false) }), h('input', { 'aria-label': 'Memo' }),
          h('section', { tabIndex: -1 }, 'Section'), h('div', { tabIndex: -1 }, 'Block'), dialog && h('div', { role: 'dialog', tabIndex: -1 }, 'Window', h('button', { onClick: () => save.mutate() }, 'Save here'), h('input', { 'aria-label': 'Note' })));
      };
      window.reopen = () => { root?.unmount(); root = createRoot(document.getElementById('root')); root.render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterContextProvider, { router }, h(App)))); };
      const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory() });
      let root; window.reopen();
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

const press = (page: Page, name: string) => page.getByRole("button", { name, exact: true }).click();
test.each<[string, string, (page: Page) => Promise<void>]>([
  ["moves it from where the press left it", "Record", page => press(page, "Save")],
  ["moves it after a press on nothing", "Record", async page => { await press(page, "Save"); await page.mouse.click(600, 600); }],
  ["leaves it with the field somebody went on to", "Memo", async page => { await press(page, "Save"); await page.getByLabel("Memo").click(); await page.keyboard.type("wor"); }],
  ["moves it from a field that closes with the answer", "Record", async page => { await press(page, "Open"); await press(page, "Save here"); await page.getByLabel("Note").click(); }],
])("a save that ends %s", async (_, holds, act) => {
  const { page } = mounted;
  await page.evaluate(() => (window as unknown as { reopen: () => void }).reopen());
  await act(page);
  await page.evaluate(() => (window as unknown as { answer: (out: string) => void }).answer("Saved"));
  await element(page.getByRole("status")).toHaveText("Saved");
  await page.evaluate(async () => { for (let i = 0; i < 6; i++) await new Promise(requestAnimationFrame); });
  if (holds === "Memo") {
    await page.keyboard.type("d");
    await element(page.getByLabel("Memo")).toHaveValue("word");
  } else await element(page.getByRole("heading", { name: holds })).toBeFocused();
});

test.each<[string, string, (page: Page) => Promise<void>]>([
  ["takes it where what had it has gone", "Record", async page => { await press(page, "Open"); await press(page, "Save here"); }],
  ["leaves it with the field somebody went on to", "Memo", async page => { await press(page, "Save"); await page.getByLabel("Memo").click(); }],
])("a move that comes after the answer %s", async (_, holds, act) => {
  const { page } = mounted;
  await page.evaluate(() => (window as unknown as { reopen: () => void }).reopen());
  await act(page);
  await page.evaluate(() => (window as unknown as { answer: (out: string) => void }).answer("Read again"));
  await element(page.getByRole("status")).toHaveText("Read again");
  await page.evaluate(async () => { for (let i = 0; i < 6; i++) await new Promise(requestAnimationFrame); });
  await element(holds === "Memo" ? page.getByLabel("Memo") : page.getByRole("heading", { name: holds })).toBeFocused();
});

test("a refusal takes it from where the press left it or from a place that takes no keys, and leaves it with the field somebody went on to", async () => {
  const { page } = mounted;
  for (const [code, on] of [["forbidden", ""], ["forbidden", "Memo"], ["validation", ""], ["validation", "Memo"], ["forbidden", "Section"], ["forbidden", "Block"], ["forbidden", "Window"]] as const) {
    await page.evaluate(() => (window as unknown as { reopen: () => void }).reopen());
    if (on === "Window") await press(page, "Open");
    await press(page, "Save");
    if (on === "Memo") await page.getByLabel("Memo").click();
    else if (on) {
      const place = page.getByText(on);
      await place.click({ position: { x: 2, y: 2 } });
      await element(place).toBeFocused();
    }
    await page.evaluate(sent => (window as unknown as { refuse: (code: string) => void }).refuse(sent), code);
    const refusal = page.getByRole("alert");
    await element(refusal).toBeVisible();
    await element(on === "Memo" ? page.getByLabel("Memo") : refusal).toBeFocused();
  }
});

test.each<[string, string, string, number, (page: Page) => Promise<unknown>, boolean?]>([
  ["the button that was pressed", "send", "closed", 409, page => page.locator("#send").press("Enter")],
  ["the field it was sent from", "First", "closed", 409, page => page.getByLabel("First").press("ControlOrMeta+Enter")],
  ["the field the refusal marks", "Name", "taken", 409, page => page.locator("#send").press("Enter")],
  ["the field a fast refusal marks", "Name", "taken", 409, page => page.locator("#send").press("Enter"), true],
  ["the way to ask for a lost answer", "check", "network", 0, page => page.locator("#send").press("Enter")],
])("a refusal in a side form gives the cursor to %s", async (_, holds, code, status, send, fast) => {
  const { page } = mounted;
  await page.evaluate(() => (window as unknown as { reopen: () => void }).reopen());
  await press(page, "Side");
  await element(page.getByRole("dialog", { name: "Side form" })).toBeVisible();
  await send(page);
  await element(page.locator("#send")).toBeDisabled();
  // An answer takes long enough for the browser to let go of what takes no keys any more; a fast one comes before that.
  if (!fast) await element.poll(() => page.evaluate(() => document.activeElement?.matches(":disabled, [inert] *") ?? true)).toBe(false);
  await page.evaluate(([sent, as]) => (window as unknown as { refuse: (code: string, status: number) => void }).refuse(sent as string, as as number), [code, status]);
  await element(holds === "send" ? page.locator("#send") : holds === "check" ? page.getByRole("button", { name: t("requestOutcome.check") }) : page.getByLabel(holds)).toBeFocused();
});
