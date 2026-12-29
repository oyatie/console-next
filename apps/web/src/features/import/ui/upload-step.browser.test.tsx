// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "upload-step-browser-test",
    viewport: { width: 1280, height: 720 },
    readySelector: "#after",
    moduleCode: `
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog } from '@console/i18n';
      import { UploadStep } from '/apps/web/src/features/import/ui/upload-step.tsx';
      import '/apps/web/src/app.css';

      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      // Telling what kind of file it is waits until the test says so.
      const read = Blob.prototype.arrayBuffer, held = new Promise(done => { window.tell = done; });
      Blob.prototype.arrayBuffer = async function () { await held; return read.call(this); };
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() },
        h('main', { className: 'page' }, h(UploadStep, { onPreview: () => {} }), h('p', { id: 'after' }, 'after'))));
    `,
  });
}, 60_000);
afterAll(() => mounted?.close());

test.each([1280, 390])("what stands below the file choice stays where the file's name put it once the kind of file is told, at %i", async (width) => {
  const { page } = mounted;
  await page.setViewportSize({ width, height: 720 });
  await page.reload();
  const go = page.getByRole("button", { name: t("import.preview"), exact: true });
  const places = () => Promise.all([page.locator("#after").boundingBox(), go.boundingBox()]);
  await expect(go).toHaveAccessibleDescription(t("import.block.file"));
  await page.locator('input[type="file"]').setInputFiles({ name: "staff.xlsx", mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", buffer: Buffer.from("PK\u0003\u0004") });
  await expect(page.getByText(t("import.chosen", { name: "staff.xlsx" }), { exact: true })).toBeVisible();
  const reading = page.getByText(t("import.reading"));
  await expect(reading).toBeVisible();
  await expect(go).toBeDisabled();
  const named = await places();
  await page.evaluate(() => (window as unknown as { tell: () => void }).tell());
  await expect(go).toBeEnabled();
  await expect(reading).toHaveCount(0);
  expect(await places()).toEqual(named);
}, 30_000);
