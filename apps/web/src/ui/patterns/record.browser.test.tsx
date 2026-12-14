// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";
import { expectPatternMatrixClean, openPatternFixture, setConsoleViewport } from "./pattern-browser-helpers";

let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await openPatternFixture("record");
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test("Record pattern passes WCAG 2.2 AA matrix, navigates SecNav, and manages overlay sheet", async () => {
  const { page } = mounted;
  await expectPatternMatrixClean(page);
  await setConsoleViewport(page, 1440, 900);

  const personalLink = page.locator('nav a[href="#sec-personal"]');
  await personalLink.click();
  expect(await personalLink.getAttribute("aria-current")).toBe("true");

  await page.getByRole("button", { name: t("uiRecord.edit"), exact: true }).click();
  await page.getByRole("dialog").waitFor();
  expect(await page.getByRole("dialog").count()).toBe(1);
  await page.keyboard.press("Escape");
  expect(await page.getByRole("dialog").count()).toBe(0);
}, 45_000);

// Shift+Tab back up a scrolled record: each focused control stops below the sticky section nav, never under it.
test("Shift+Tab keeps record focus clear of the sticky section nav", async () => {
  const { page } = mounted;
  await setConsoleViewport(page, 1440, 420);
  await page.evaluate(() => {
    const add = (id: string, at: Element, first: boolean) => {
      const button = Object.assign(document.createElement("button"), { id, textContent: id });
      if (first) at.prepend(button); else at.append(button);
    };
    add("focus-top", document.getElementById("sec-basic")!, true);
    add("focus-bottom", document.getElementById("sec-history")!, false);
    window.scrollTo(0, document.documentElement.scrollHeight);
  });
  try {
    await page.locator("#focus-bottom").focus();
    const covered: string[] = [];
    let last = "";
    for (let stop = 0; stop < 20; stop++) {
      await page.keyboard.press("Shift+Tab");
      const at = await page.evaluate(() => {
        const focus = document.activeElement as HTMLElement;
        const bar = document.querySelector("[data-pinned-bar]")!.getBoundingClientRect();
        return { id: focus.id || focus.tagName, top: focus.getBoundingClientRect().top, bar: bar.bottom, inBar: Boolean(focus.closest("[data-pinned-bar]")) };
      });
      if (at.inBar) break;
      last = at.id;
      if (at.top < at.bar - 0.5) covered.push(`${at.id} at ${Math.round(at.top)} under ${Math.round(at.bar)}`);
      if (at.id === "focus-top") break;
    }
    expect(covered).toEqual([]);
    // The walk ended on the top control, so it checked every control between the two.
    expect(last).toBe("focus-top");
  } finally {
    await page.evaluate(() => document.querySelectorAll("#focus-top, #focus-bottom").forEach(el => el.remove()));
  }
}, 45_000);

// A section's jump margin is its own --space-4 unless a sticky nav is drawn: never before one is, nor after it goes.
test("a record section's scroll margin clears its sticky nav only while the nav is drawn", async () => {
  const record = await mountBrowserModule({
    slug: "record-sticky-test",
    readySelector: '[data-pattern="record"]',
    viewport: { width: 1440, height: 900 },
    moduleCode: `
      import '/apps/web/src/app.css';
      // Imported before the pattern, so the pattern's rules come later: the order in which its focus rule took the margin.
      import { RecordSection } from '/apps/web/src/ui/record/record-section.tsx';
      import { RecordPattern } from '/apps/web/src/ui/patterns/record.tsx';
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      const q = { isPending: false, error: null, data: { id: '1' }, refetch() {} };
      function Example() {
        const [nav, setNav] = useState(false);
        return h('main', null,
          h('button', { id: 'toggle-nav', onClick: () => setNav(!nav) }, 'nav'),
          h(RecordPattern, { q, head: { title: 'Record' }, secNav: nav ? h('nav', { 'aria-label': 'Sections' }, h('a', { href: '#sec-a' }, 'A')) : undefined,
            sections: h(RecordSection, { id: 'sec-a', title: 'A' }, h('p', null, 'a')) }));
      }
      createRoot(document.getElementById('root')).render(h(Example));
    `,
  });
  try {
    const { page } = record;
    const margins = () => page.evaluate(() => {
      const probe = document.body.appendChild(Object.assign(document.createElement("div"), { style: "position:absolute;width:var(--space-4)" }));
      const space = getComputedStyle(probe).width;
      probe.remove();
      const bar = document.querySelector("[data-pinned-bar]");
      return { section: getComputedStyle(document.getElementById("sec-a")!).scrollMarginTop, space, bar: bar ? `${(bar as HTMLElement).offsetHeight + 16}px` : null };
    });
    const none = await margins();
    expect(none.section).toBe(none.space);
    await page.locator("#toggle-nav").click();
    await expect.poll(async () => (await margins()).bar).not.toBeNull();
    await expect.poll(async () => { const drawn = await margins(); return drawn.section === drawn.bar; }).toBe(true);
    await page.locator("#toggle-nav").click();
    await expect.poll(async () => (await margins()).bar).toBeNull();
    const gone = await margins();
    expect(gone.section).toBe(gone.space);
  } finally {
    await record.close();
  }
}, 60_000);

// A first read's skeleton fills its page, so the frame holds more than the shell's main: the route tabs above the head
// keep their row through it, and the head does not drop under a pointer when the record lands.
test("route tabs keep their row while the record's first read is out", async () => {
  const record = await mountBrowserModule({
    slug: "record-tabs-pending-test",
    readySelector: '[data-pattern="record"]',
    viewport: { width: 1280, height: 720 },
    moduleCode: `
      import '/apps/web/src/app.css';
      import { RecordPattern } from '/apps/web/src/ui/patterns/record.tsx';
      import { TabNav } from '/apps/web/src/ui/tabs/tabs.tsx';
      import { tabClass } from '/apps/web/src/ui/tabs/tab-class.ts';
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      function Example() {
        const [landed, setLanded] = useState(false);
        const q = landed ? { isPending: false, error: null, data: { id: '1' }, refetch() {} }
          : { isPending: true, fetchStatus: 'fetching', error: null, data: undefined, refetch() {} };
        // The console shell's main: a column with its own height, under a top bar.
        return h('div', { style: { display: 'flex', flexDirection: 'column', height: '100dvh' } },
          h('button', { id: 'land', onClick: () => setLanded(true) }, 'land'),
          h('main', { style: { display: 'flex', flexDirection: 'column', flex: 1, minHeight: 0 } },
            h(RecordPattern, { q, head: { title: 'Record' },
              tabs: h(TabNav, { label: 'Views', overflow: 'scroll' }, h('a', { href: '#a', className: tabClass, 'aria-current': 'page' }, 'A'), h('a', { href: '#b', className: tabClass }, 'B')),
              sections: h('p', null, 'a') })));
      }
      createRoot(document.getElementById('root')).render(h(Example));
    `,
  });
  try {
    const { page } = record;
    const row = () => page.evaluate(() => {
      const nav = document.querySelector('[data-pattern="record"] > nav')!.getBoundingClientRect();
      return { nav: Math.round(nav.height), head: Math.round(document.querySelector('[data-pattern="record"] > [data-edge]')!.getBoundingClientRect().top) };
    });
    const pending = await row();
    await page.locator("#land").click();
    await page.locator('[data-pattern="record"] p').waitFor();
    expect(pending).toEqual(await row());
  } finally {
    await record.close();
  }
}, 60_000);
