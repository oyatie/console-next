// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as element } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "title-add-test",
    readySelector: "button",
    // The form redraws with every character, as the sheets that hold this do.
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog } from '@console/i18n';
      import { TitleAdd } from '/apps/web/src/features/people/ui/title-add.tsx';
      await loadCatalog('ko');
      const Form = () => { const [memo, setMemo] = useState(''); return h('div', null, h(TitleAdd, { kind: 'JOB', what: 'Job', onAdded: () => {} }), h('input', { 'aria-label': 'Memo', value: memo, onChange: e => setMemo(e.target.value) })); };
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(Form)));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

test("an open title field takes the focus once, and leaves it to the field pressed next", async () => {
  const { page } = mounted;
  await page.getByRole("button", { name: t("lifecycle.appoint.add", { what: "Job" }), exact: true }).click();
  const title = page.getByRole("textbox", { name: t("lifecycle.appoint.addLabel", { what: "Job" }), exact: true });
  await element(title).toBeFocused();
  await page.getByLabel("Memo", { exact: true }).click();
  await page.keyboard.type("Moved");
  await element(page.getByLabel("Memo", { exact: true })).toHaveValue("Moved");
  await element(title).toHaveValue("");
});
