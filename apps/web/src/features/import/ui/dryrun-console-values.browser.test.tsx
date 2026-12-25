// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";

// A value the catalog matched without asking is listed so it can be overridden: in the Console look, choosing its row opens
// its answer in the inspector, as a served question's does.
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
  run_id: 'run-1', input_rows: 2, candidate_rows: 2, preserved_rows: 0,
  insert_candidates: 2, update_candidates: 0, unchanged_rows: 0, excluded_rows: 0, unsettled_rows: 0,
  companies: [], org_unit_bound_rows: 2, org_unit_unbound_rows: 0, unresolved_org_units: [],
  dry_run_digest: 'a'.repeat(64), decisions: {}, remembered: [], auto_mapped: [{ value: 'Full-time', code: 'REGULAR', rows: 2 }],
  employment_type_empty_rows: 0, unplaced: { rows: 0, by_reason: {} }, phone_unstored_rows: 0,
  review: { count: 0, blocking: 0, items: [], groups: [] },
  rows: [{ source_key: 'S1:2', sheet: 'S1', row: 2, name: 'RowA', outcome: 'insert' }, { source_key: 'S1:3', sheet: 'S1', row: 3, name: 'RowB', outcome: 'insert' }],
};
if (location.search === '?exits') {
  const day = (row) => ({ id: 'S1:' + row + '#exit', reason: 'exit_unconfirmed', blocking: true, sheet: 'S1', row, field: 'exit_date', value: '2026-03-31', rows: 1,
    source_column: 'Insurance ended', resolution: { decision: 'exit_map', key: 'Insurance ended', choices: ['last_day', 'day_after'] } });
  Object.assign(dry, { insert_candidates: 0, unsettled_rows: 2, review: { count: 2, blocking: 2, items: [day(2), day(3)], groups: [] },
    rows: dry.rows.map((r) => ({ ...r, outcome: 'refused', refusal_code: 'exit_unconfirmed', refusal_field: 'exit_date' })) });
}
const noop = () => undefined;
const shell = (p) => createElement('div', null, p.body, createElement(ImportConsoleInspector, {
  dry, picks: initialPicks(), currentItem: p.currentItem, activeRow: p.activeRow, sexMapped: p.sexMapped, busy: p.resolveBusy,
  onResolve: p.onResolve, onSheets: p.onSheets, onDryRun: p.onDryRun, onExpired: p.onExpired,
}));
createRoot(document.getElementById('root')).render(
  createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) },
    createElement(DryRunStep, { picks: initialPicks(), onPicks: (p) => { window.sent = p; }, dry, onDryRun: noop, onApplied: noop, onJob: noop, onExpired: noop, onSheets: noop, onRestart: noop, consoleShell: shell })),
);
`;

let h: Awaited<ReturnType<typeof startHarness>>;

beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("dryrun-console-values", HARNESS_CODE);
}, 60_000);

afterAll(() => h?.close());

test("choosing a catalog-matched value opens its answer in the Console inspector", async () => {
  const values = h.page.getByRole("grid", { name: t("importValues.title", { kind: t("import.decision.employment_type_map") }) });
  await openBrowserTestPage(h.page, h.url, values);
  const inspector = h.page.locator("section").filter({ has: h.page.locator("#import-inspector") });
  await expect(inspector.locator("#import-resolve")).toHaveCount(0);
  await values.getByRole("row").filter({ hasText: "Full-time" }).click();
  await expect(inspector.locator("section[aria-labelledby='import-resolve']")).toContainText("Full-time");
}, 60_000);

test("an exit date that may mean no exit is answered for all its people in one press, or for one of them", async () => {
  const values = h.page.getByRole("grid", { name: t("importValues.title", { kind: t("importValues.kind.exit_map") }) });
  await openBrowserTestPage(h.page, `${h.url}?exits`, values);
  await expect(values.getByRole("row").filter({ hasText: "Insurance ended" })).toContainText("2");
  const answer = (group: string, name: string) => h.page.getByRole("group", { name: group }).getByRole("button", { name });
  const sent = () => h.page.evaluate(() => (window as unknown as { sent: { exit_map: object; exit_rows: object } }).sent);
  await answer(t("importReview.exit.all", { label: "Insurance ended", count: 2 }), t("importValues.exit.stays")).click();
  expect(await sent()).toMatchObject({ exit_map: { "Insurance ended": null }, exit_rows: {} });
  await h.page.getByRole("row").filter({ hasText: "RowB" }).click();
  await answer(t("importReview.exit.one"), t("importValues.exit.day_after")).click();
  expect(await sent()).toMatchObject({ exit_map: {}, exit_rows: { "S1:3": "day_after" } });
}, 60_000);
