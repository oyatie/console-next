// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "worklist-parts-test",
    readySelector: "select",
    viewport: { width: 390, height: 844 },
    moduleCode: `
      import React from 'react';
      import { createRoot } from 'react-dom/client';
      import { WorklistSegmentBar } from '/apps/web/src/ui/patterns/worklist-parts.tsx';
      import '/apps/web/src/app.css';
      const items = [{ id: 'all', label: 'All', count: 3 }, { id: 'open', label: 'Open', count: '' }, { id: 'closed', label: 'Closed' }];
      createRoot(document.getElementById('root')).render(
        React.createElement(WorklistSegmentBar, { label: 'Status', phoneSelect: true, items, value: 'all', onChange: () => {} }));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

// A count still loading holds its slot on the chips (an empty string); the phone's select names no count for it.
test("the phone status select names only the counts it has", async () => {
  expect(await mounted.page.locator("option").allTextContents()).toEqual(["All (3)", "Open", "Closed"]);
});
