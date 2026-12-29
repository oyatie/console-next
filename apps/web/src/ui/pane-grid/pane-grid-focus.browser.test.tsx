// SPDX-License-Identifier: LicenseRef-Proprietary
import { loadCatalog, t } from "@console/i18n";
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "pane-grid-focus-race-test",
    viewport: { width: 1440, height: 900 },
    readySelector: "[data-focus-race-grid]",
    moduleCode: `
      import React, { StrictMode, useRef, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      // The app's styles first, as the built app orders them: a module's own rules (the pane's widths) come after.
      import '/apps/web/src/app.css';
      import { PaneGrid } from '/apps/web/src/ui/pane-grid/pane-grid.tsx';
      import { TreeView } from '/apps/web/src/ui/tree/tree.tsx';
      await loadCatalog('ko');
      function App() {
        const [selected, setSelected] = useState(null);
        const [restoreCalls, setRestoreCalls] = useState(0);
        const [reading, setReading] = useState(false);
        const [saving, setSaving] = useState(false);
        window.read = () => setReading(false);
        const rowA = useRef(null), rowB = useRef(null);
        return React.createElement('main', { 'data-focus-race-grid': '', 'data-restore-calls': String(restoreCalls) },
          React.createElement('button', { type: 'button', 'data-outside': '' }, 'Outside'),
          React.createElement('button', { type: 'button', onClick: () => { setSelected(null); setSaving(true); } }, 'Save'),
          React.createElement('button', { type: 'button', 'data-reset': '', onClick: () => { setSelected(null); setRestoreCalls(0); } }, 'Reset'),
          React.createElement(PaneGrid, {
            onSelect: setSelected,
            main: React.createElement('div', null,
              !reading && React.createElement('button', { ref: rowA, type: 'button', 'data-row-id': 'a', onClick: () => setSelected('a') }, 'Row A'),
              React.createElement('button', { ref: rowB, type: 'button', 'data-row-id': 'b' }, 'Row B'),
            ),
            record: saving ? {
              id: 'save', label: 'Save pane', title: 'Save 2 days', takesFocus: true, onClose: () => setSaving(false), returnFocus: () => rowB.current,
              children: React.createElement('button', { type: 'button' }, 'Confirm'),
            } : selected ? {
              id: selected, label: 'Record pane', title: 'Record ' + selected,
              // The row to return to can be read again as the pane closes.
              onClose: () => { setSelected(null); setReading(Boolean(window.late)); },
              returnFocus: () => { setRestoreCalls(c => c + 1); return rowA.current; },
              children: React.createElement('div', null,
                React.createElement('button', { type: 'button', 'data-inside-pane': '' }, 'Inside'),
                React.createElement('button', { type: 'button', 'aria-haspopup': 'listbox', 'aria-expanded': 'true' }, 'Open select'),
                React.createElement(TreeView, {
                  label: 'Units', roots: [{ id: 'Head office', children: [{ id: 'Sales', children: [] }] }], childrenOf: u => u.children,
                  textValue: u => u.id, row: u => u.id, onSelect: () => {}, required: true, expanded: new Set(['Head office']), onExpandedChange: () => {},
                }),
              ),
            } : null,
          }),
        );
      }
      createRoot(document.getElementById('root')).render(React.createElement(StrictMode, null, React.createElement(App)));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test("PaneGrid rAF returnFocus preserves intentional focus moved before rAF and still restores when focus fell to body", async () => {
  const { page } = mounted;
  const main = page.locator("[data-focus-race-grid]");

  const moveBeforeRaf = (startSel: string, nextSel: string) =>
    page.evaluate(
      ([start, next]) =>
        new Promise<string | null>(resolve => {
          const trigger = document.querySelector<HTMLElement>(start);
          const target = document.querySelector<HTMLElement>(next);
          trigger?.focus();
          const obs = new MutationObserver(() => {
            if (!document.querySelector('[data-pane="record"]')) {
              obs.disconnect();
              target?.focus();
              requestAnimationFrame(() =>
                requestAnimationFrame(() => {
                  const active = document.activeElement;
                  resolve(active?.getAttribute("data-row-id") ?? (active?.hasAttribute("data-outside") ? "outside" : active?.tagName ?? null));
                }),
              );
            }
          });
          obs.observe(document.body, { childList: true, subtree: true });
          trigger?.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
        }),
      [startSel, nextSel] as const,
    );

  // Case 1: focus stayed in center (outside closing pane) and moves to row B before rAF fires
  await page.locator('[data-row-id="a"]').click();
  await page.locator('[data-pane="record"]').waitFor();
  expect(await moveBeforeRaf('[data-row-id="a"]', '[data-row-id="b"]')).toBe("b");
  expect(await main.getAttribute("data-restore-calls")).toBe("0");

  // Case 2: focus was inside closing pane (falls back to body on unmount) and moves outside before rAF fires
  await page.locator("[data-reset]").click();
  await page.locator('[data-row-id="a"]').click();
  await page.locator('[data-pane="record"]').waitFor();
  expect(await moveBeforeRaf("[data-inside-pane]", "[data-outside]")).toBe("outside");
  expect(await main.getAttribute("data-restore-calls")).toBe("0");

  // Case 3: focus was inside closing pane and stays lost on body -> returnFocus restores row A
  await page.locator("[data-reset]").click();
  await page.locator('[data-row-id="a"]').click();
  await page.locator('[data-pane="record"]').waitFor();
  await page.locator("[data-inside-pane]").focus();
  await page.keyboard.press("Escape");
  await expect.poll(() => page.locator('[data-pane="record"]').count()).toBe(0);
  await expect.poll(() => page.evaluate(() => document.activeElement?.getAttribute("data-row-id") ?? null)).toBe("a");
  // The call moves the focus at once; React draws its count a moment later.
  await expect.poll(() => main.getAttribute("data-restore-calls")).toBe("1");
});

// Escape twice from a full screen unit closed it before the person's record behind it was read, and the focus went nowhere.
test.each(["nothing", "a press beside it"])("the control to return to is waited for while it is still being read, until somebody goes on (%s)", async meanwhile => {
  const { page } = mounted;
  await page.locator("[data-reset]").click();
  await page.locator('[data-row-id="a"]').click();
  await page.locator("[data-inside-pane]").focus();
  await page.evaluate(() => { Object.assign(window, { late: true }); });
  await page.keyboard.press("Escape");
  await page.locator('[data-row-id="a"]').waitFor({ state: "detached" });
  // The first try comes a frame after the pane has closed, whatever is pressed before it.
  await page.evaluate(async () => { for (let frames = 0; frames < 2; frames += 1) await new Promise(requestAnimationFrame); });
  if (meanwhile !== "nothing") await page.mouse.click(700, 700);
  const focused = await page.evaluate(async () => {
    (window as unknown as { read(): void }).read();
    for (let frames = 0; frames < 10; frames += 1) await new Promise(requestAnimationFrame);
    Object.assign(window, { late: false });
    return document.activeElement?.getAttribute("data-row-id") ?? document.activeElement?.tagName;
  });
  expect(focused).toBe(meanwhile === "nothing" ? "a" : "BODY");
});

test("a turn of the device keeps focus in the open record when the control it was on is not drawn at the new width", async () => {
  const { page } = mounted;
  const at = () => page.evaluate(() => {
    const el = document.activeElement;
    return !el || el === document.body ? "BODY" : el.getAttribute("data-row-id") ?? el.textContent;
  });
  await page.locator("[data-reset]").click();
  try {
    await page.setViewportSize({ width: 390, height: 844 });
    await page.locator('[data-row-id="a"]').click();
    // One column: the record opens on its way back, which wider screens do not draw.
    await expect.poll(at).toBe(t("common.back"));
    await page.setViewportSize({ width: 844, height: 390 });
    await expect.poll(at).toBe("Record a");
    // Back at one column the title is still drawn, so focus stays on it.
    await page.setViewportSize({ width: 390, height: 844 });
    await expect.poll(at).toBe("Record a");
    // The close button is drawn beside the list only; turning away from it keeps focus in the record too.
    await page.setViewportSize({ width: 844, height: 390 });
    await page.getByRole("button", { name: t("common.closePanel"), exact: true }).focus();
    await page.setViewportSize({ width: 390, height: 844 });
    await expect.poll(at).toBe("Record a");
    // Focus let go of on a control that is still drawn stays where the person left it.
    await page.locator("[data-inside-pane]").focus();
    await page.locator("[data-inside-pane]").evaluate(el => (el as HTMLElement).blur());
    expect(await at()).toBe("BODY");
    await page.locator("[data-inside-pane]").focus();
    await page.keyboard.press("Escape");
    await expect.poll(() => page.locator('[data-pane="record"]').count()).toBe(0);
    await expect.poll(at).toBe("a");
  } finally {
    await page.setViewportSize({ width: 1440, height: 900 });
  }
});

test("Escape from an unfolded tree row closes the record pane, and an open select keeps it", async () => {
  const { page } = mounted;
  await page.locator("[data-reset]").click();
  await page.locator('[data-row-id="a"]').click();
  const record = page.locator('[data-pane="record"]');
  await page.getByRole("button", { name: "Open select", exact: true }).press("Escape");
  await expect.poll(() => record.count()).toBe(1);
  const unfolded = page.getByRole("row", { name: "Head office", exact: true });
  expect(await unfolded.getAttribute("aria-expanded")).toBe("true");
  await unfolded.press("Escape");
  await expect.poll(() => record.count()).toBe(0);
});

test("a pane that is a task takes the focus as it opens and gives it back to the place it names", async () => {
  const { page } = mounted;
  await page.getByRole("button", { name: "Save", exact: true }).press("Enter");
  await expect.poll(() => page.evaluate(() => document.activeElement?.textContent)).toBe("Save 2 days");
  await page.keyboard.press("Escape");
  await expect.poll(() => page.evaluate(() => document.activeElement?.textContent)).toBe("Row B");
});
