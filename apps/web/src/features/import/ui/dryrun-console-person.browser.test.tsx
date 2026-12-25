// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";

// The side panel is about one person: the one chosen, though somebody else's question is open, and after an answer the
// next question with its own person.
const cell = (column: string, text: string, day = "last_day", last: string | null = null) => ({ column, label: `Head ${column}`, text, day, last });
const review = (blocking: boolean) => ({ count: 1, blocking: blocking ? 1 : 0, groups: [], items: [{ id: "q", sheet: "S1", row: 4, reason: "invalid_date", field: "exit_date", value: "soon", rows: 1, blocking, resolution: { decision: "exclusions", key: "S1:4", choices: [] } }] });
const HARNESS_CODE = `
import { createElement, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { DryRunStep } from '/apps/web/src/features/import/ui/dryrun-step.tsx';
import { ImportConsoleInspector } from '/apps/web/src/features/import/ui/import-console-inspector.tsx';
import { initialPicks } from '/apps/web/src/features/import/domain/steps.ts';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const first = {
  run_id: 'run-1', input_rows: 2, candidate_rows: 2, preserved_rows: 0,
  insert_candidates: 1, update_candidates: 0, unchanged_rows: 0, excluded_rows: 0, unsettled_rows: 1,
  companies: [], org_unit_bound_rows: 2, org_unit_unbound_rows: 0, unresolved_org_units: [],
  dry_run_digest: 'a'.repeat(64), decisions: {}, remembered: [], auto_mapped: [],
  employment_type_empty_rows: 0, unplaced: { rows: 0, by_reason: {} }, phone_unstored_rows: 0,
  review: ${JSON.stringify(review(true))},
  rows: [
    { source_key: 'S1:3', sheet: 'S1', row: 3, name: 'Unused', outcome: 'insert', exit_cells: ${JSON.stringify([cell("C", "2026-02-28", "last_day", "2026-02-28"), cell("E", "2027-01-01", "not_exit")])} },
    { source_key: 'S1:4', sheet: 'S1', row: 4, name: 'Text', outcome: 'refused', refusal_code: 'invalid_date', refusal_field: 'exit_date', exit_cells: ${JSON.stringify([cell("C", "soon")])} },
  ],
};
const noop = () => undefined;
function Page() {
  const [dry, setDry] = useState(first);
  const shell = (p) => createElement('div', null, p.body, p.actions, createElement(ImportConsoleInspector, {
    dry, picks: initialPicks(), currentItem: p.currentItem, activeRow: p.activeRow, sexMapped: p.sexMapped, busy: p.resolveBusy,
    onResolve: p.onResolve, onSheets: p.onSheets, onDryRun: p.onDryRun, onExpired: p.onExpired,
  }));
  return createElement(DryRunStep, { picks: initialPicks(), onPicks: noop, dry, onDryRun: (next) => setDry({ ...first, ...next }), onApplied: noop, onJob: noop, onExpired: noop, onSheets: noop, onRestart: noop, consoleShell: shell });
}
createRoot(document.getElementById('root')).render(
  createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) }, createElement(Page)));
`;

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("dryrun-console-person", HARNESS_CODE);
}, 60_000);
afterAll(() => h?.close());

test("a chosen person is answered for alone, and the next question opens after that", async () => {
  const sent: unknown[] = [];
  await h.page.route("**/api/v1/**", (route) => route.fulfill({ json: { review: review(sent.length < 2) } }));
  await h.page.route("**/api/v1/employees/import/run-1/cells", (route) => (sent.push(route.request().postDataJSON().cells), route.fulfill({ json: {} })));
  const panel = h.page.locator("section").filter({ has: h.page.locator("#import-inspector") });
  const works = panel.getByRole("button", { name: t("importSheet.exit.works") });
  const only = async (row: number, name: string) => {
    const who = t("import.rows.detail", { sheet: "S1", row, name });
    await expect(panel.getByRole("group", { name: who })).toBeVisible();
    await expect(works).toHaveCount(1);
    await expect(works).toHaveAccessibleDescription(who);
  };
  const exits = h.page.getByRole("grid", { name: t("importSheet.exit.cells") });
  await openBrowserTestPage(h.page, h.url, exits);
  await only(4, "Text");

  // From the exit list, though the question about somebody else is open.
  await exits.getByRole("row").filter({ hasText: "Head E" }).click();
  await h.page.getByRole("grid", { name: "S1 · Head E" }).getByRole("row").filter({ hasText: "Unused" }).click();
  await only(3, "Unused");
  await works.click();
  await expect.poll(() => sent).toEqual([{ "S1:3": { "exit_date:C": "not_exit" } }]);
  await only(4, "Text");

  // From the rows as well. A question that need not be answered does not take the page from them after the answer.
  await h.page.getByRole("grid", { name: t("import.rows.title") }).getByRole("row").filter({ hasText: "Unused" }).click();
  await only(3, "Unused");
  await works.click();
  await expect.poll(() => sent.length).toBe(2);
  await expect(h.page.getByRole("button", { name: t("import.apply", { insert: 1, update: 0 }) })).toBeEnabled();
  await only(3, "Unused");
}, 60_000);
