// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";

// A row without a name and a total row are said and never planned: beside them stands no other person's row, and the apply
// counts what it leaves out as the file of those rows and the result do.
const HARNESS_CODE = `
import { createElement } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { DryRunStep } from '/apps/web/src/features/import/ui/dryrun-step.tsx';
import { ImportConsoleInspector } from '/apps/web/src/features/import/ui/import-console-inspector.tsx';
import { initialPicks } from '/apps/web/src/features/import/domain/steps.ts';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const dry = {
  run_id: 'run-1', input_rows: 4, candidate_rows: 2, preserved_rows: 2,
  insert_candidates: 1, update_candidates: 0, unchanged_rows: 0, excluded_rows: 0, unsettled_rows: 1,
  companies: [], org_unit_bound_rows: 1, org_unit_unbound_rows: 0, unresolved_org_units: [],
  dry_run_digest: 'a'.repeat(64), decisions: {}, remembered: [], auto_mapped: [],
  employment_type_empty_rows: 0, unplaced: { rows: 0, by_reason: {} }, phone_unstored_rows: 0,
  review: { count: 3, blocking: 1, groups: [], items: [
    { id: 'S1:3#rrn_mod11_invalid', reason: 'rrn_mod11_invalid', blocking: true, sheet: 'S1', row: 3, rows: 1 },
    { id: 'sheet:S1#name_missing@A4', reason: 'name_missing', blocking: false, sheet: 'S1', row: 4, cell: 'A4', rows: 1 },
    { id: 'sheet:S1#summary_row_skipped@5', reason: 'summary_row_skipped', blocking: false, sheet: 'S1', row: 5, rows: 1 },
  ] },
  rows: [
    { source_key: 'S1:2', sheet: 'S1', row: 2, name: 'RowA', outcome: 'insert' },
    { source_key: 'S1:3', sheet: 'S1', row: 3, name: 'RowB', outcome: 'refused', refusal_code: 'rrn_mod11_invalid' },
  ],
  nameless_rows: [{ sheet: 'S1', row: 4, source_key: 'S1:4', employee_number: 'E-4', outcome: 'refused', reason_code: 'name_missing' }],
};
const noop = () => undefined;
const shell = (p) => createElement('div', null, p.body, p.consequence, p.actions, createElement(ImportConsoleInspector, {
  dry, picks: initialPicks(), currentItem: p.currentItem, activeRow: p.activeRow, sexMapped: p.sexMapped, busy: p.resolveBusy,
  onResolve: p.onResolve, onSheets: p.onSheets, onDryRun: p.onDryRun, onExpired: p.onExpired,
}));
createRoot(document.getElementById('root')).render(
  createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
    createElement(DryRunStep, { picks: initialPicks(), onPicks: noop, dry, onDryRun: noop, onApplied: noop, onJob: noop, onExpired: noop, onSheets: noop, onRestart: noop, consoleShell: shell })),
);
`;

let h: Awaited<ReturnType<typeof startHarness>>;

beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("dryrun-left-out", HARNESS_CODE);
}, 60_000);

afterAll(() => h?.close());

test("a row nobody is planned from shows no other person beside it, and the apply counts every row it leaves out", async () => {
  const items = h.page.getByRole("grid", { name: t("importReview.title", { count: 3 }) });
  await openBrowserTestPage(h.page, h.url, items);
  const inspector = h.page.locator("section").filter({ has: h.page.locator("#import-inspector") });
  await expect(inspector).toContainText("RowB");
  await h.page.getByRole("button", { name: t("importReview.filter.all", { count: 3 }) }).click();
  for (const reason of ["name_missing", "summary_row_skipped"] as const) {
    await items.getByRole("row").filter({ hasText: t(`importReview.reason.${reason}`) }).click();
    await expect(inspector.locator("#import-resolve")).toHaveText(t(`importReview.reason.${reason}`));
    await expect(inspector).not.toContainText(/Row[AB]/);
  }
  // A row opened in the list beside such a question is shown, until another question is opened.
  await h.page.getByRole("grid", { name: t("import.rows.title") }).getByRole("row").filter({ hasText: "RowA" }).click();
  await expect(inspector).toContainText("RowA");
  await items.getByRole("row").filter({ hasText: t("importReview.reason.name_missing") }).click();
  await expect(inspector).not.toContainText(/Row[AB]/);

  await h.page.getByText(t("import.apply.skipUnresolvedAck", { count: 1 })).click();
  await expect(h.page.getByRole("button", { name: t("import.apply.partial", { insert: 1, update: 0, skipped: 2 }) })).toBeVisible();
  await expect(h.page.getByRole("button", { name: t("import.downloadUnresolvedCsv", { count: 2 }) })).toBeVisible();
}, 60_000);
