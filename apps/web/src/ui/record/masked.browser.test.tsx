// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "masked-code-face-test",
    readySelector: "[data-faces-ready]",
    viewport: { width: 1440, height: 900 },
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { Masked } from '/apps/web/src/ui/record/masked.tsx';
      createRoot(document.getElementById('root')).render(h('main', { 'data-faces-ready': '' },
        h('p', { 'data-face': 'masked' }, h(Masked, null, '900101-1******')),
        h('p', null, h('span', { className: 'code', 'data-face': 'code' }, 'OC-2026-0418'))));
    `,
  });
}, 60_000);
afterAll(async () => {
  await mounted?.close();
});

const faces = (theme: "light" | "dark") => mounted.page.evaluate(mode => {
  document.documentElement.dataset.theme = mode;
  const read = (el: Element) => ({ font: getComputedStyle(el).fontFamily, tracking: getComputedStyle(el).letterSpacing });
  return {
    body: read(document.body).font,
    masked: read(document.querySelector("[data-face='masked'] > span")!),
    code: read(document.querySelector("[data-face='code']")!).font,
  };
}, theme);

test("codes and masked values read in the body face, untracked, in light and dark themes", async () => {
  for (const theme of ["light", "dark"] as const) {
    const { body, masked, code } = await faces(theme);
    expect(body, theme).not.toContain("monospace");
    expect(masked, theme).toEqual({ font: body, tracking: "normal" });
    expect(code, theme).toBe(body);
  }
});
