// SPDX-License-Identifier: LicenseRef-Proprietary
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";
import { commitLabel } from "../../../ui/composer/actions";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { OriginalEvidenceSheet } from '/apps/web/src/features/audit/ui/original-evidence-sheet.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client: new QueryClient() },
  e(OriginalEvidenceSheet, { close: () => {}, registered: () => {} })));
`;

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => { await loadCatalog("ko"); h = await startHarness("original-evidence", code); }, 60_000);
afterAll(async () => { await h?.close(); });

test("files corrected on disk under their own names are sent as they are when chosen again", async () => {
  const { page } = h;
  const folder = mkdtempSync(join(tmpdir(), "evidence-"));
  const sent: string[][] = [];
  await page.route("**/api/v1/**", route => {
    const { original_base64, timestamp_token_base64 } = route.request().postDataJSON();
    sent.push([original_base64, timestamp_token_base64].map(text => Buffer.from(text, "base64").toString()));
    return route.fulfill({ status: 422, json: { error: { code: "evidence_timestamp_invalid", message: "" } } });
  });
  const fields = [["contract.pdf", page.getByLabel(t("audit.upload.original"))], ["contract.tsr", page.getByLabel(t("audit.upload.token"))]] as const;
  const choose = async (text: string) => {
    for (const [name, field] of fields) {
      writeFileSync(join(folder, name), `${name} ${text}`);
      const picker = page.waitForEvent("filechooser");
      await field.click();
      await (await picker).setFiles(join(folder, name));
    }
  };
  try {
    await openBrowserTestPage(page, h.url, fields[0][1]);
    await page.getByLabel(t("audit.upload.documentTitle")).fill("Contract");
    await page.getByLabel(t("audit.upload.source")).fill("C-1");
    await choose("first");
    await choose("corrected copy");
    // A picker closed without a choice keeps the file, and the form still names it.
    for (const [name, field] of fields) {
      const picker = page.waitForEvent("filechooser");
      await field.click();
      await picker;
      await expect(page.getByText(name)).toBeVisible();
    }
    await page.getByRole("button", { name: commitLabel({ kind: "evidenceOriginal", mode: "record" }), exact: true }).click();
    await expect(page.getByText(t("audit.upload.invalidTimestamp"))).toBeVisible();
    expect(sent).toEqual([["contract.pdf corrected copy", "contract.tsr corrected copy"]]);
  } finally {
    rmSync(folder, { recursive: true });
  }
}, 60_000);
