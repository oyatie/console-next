// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";

// Text in an exit column that is no date is settled by one press for everybody with it, and a person of the list, or of
// the dates that were no exit, can be given a last working day before the import.
const cell = (column: string, text: string, day = "last_day", last: string | null = null) => ({ column, label: `Head ${column}`, text, day, last });
const person = (n: number, outcome: string, ...exit_cells: object[]) => ({ source_key: `k${n}`, sheet: "Staff", row: n, name: `Synthetic ${n}`, outcome, exit_cells });
const rows = [
  person(2, "refused", cell("D", "here")),
  person(3, "refused", cell("D", "here"), cell("C", "2026-02-28", "day_after", "2026-02-27")),
  person(4, "insert", cell("E", "2027-01-01", "not_exit")),
];
const HARNESS_CODE = `
import { createElement, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { ExitCells, ExitDates } from '/apps/web/src/features/import/ui/exit-cells.tsx';
import { initialPicks } from '/apps/web/src/features/import/domain/steps.ts';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const noop = () => undefined;
const rows = ${JSON.stringify(rows)};
const common = { picks: initialPicks(), busy: false, onDryRun: noop, onExpired: noop };
function Page() {
  const [person, onPerson] = useState();
  const row = rows.find((r) => r.source_key === person);
  return createElement('main', null, createElement(ExitCells, { ...common, dry: { run_id: 'run-1', rows }, person, onPerson }),
    row && createElement(ExitDates, { ...common, key: person, row, runId: 'run-1' }));
}
createRoot(document.getElementById('root')).render(createElement(QueryClientProvider, { client: new QueryClient() }, createElement(Page)));
`;

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("import-exit-cells", HARNESS_CODE);
}, 60_000);
afterAll(() => h?.close());

test("one press or one typed date says of each cell what the file would", async () => {
  const sent: unknown[] = [];
  await h.page.route("**/api/v1/employees/import/run-1/cells", (route) => (sent.push(route.request().postDataJSON().cells), route.fulfill({ json: {} })));
  await h.page.route("**/api/v1/employees/import/run-1/dry-run", (route) => route.fulfill({ json: { run_id: "run-1", rows } }));
  const groups = h.page.getByRole("grid", { name: t("importSheet.exit.cells") });
  await openBrowserTestPage(h.page, h.url, groups);
  const saved = async (count: number) => { await expect.poll(() => sent.length).toBe(count); return sent[count - 1]; };

  // Another cell says that one of them left: the press speaks of the text alone.
  await groups.getByRole("row").filter({ hasText: "here" }).click();
  await h.page.getByRole("button", { name: t("importSheet.exit.noneExit", { text: "here", count: 2 }) }).click();
  expect(await saved(1)).toEqual({ k2: { "exit_date:D": "not_exit" }, k3: { "exit_date:D": "not_exit" } });

  // One of them did leave: every filled exit cell is shown with what its column holds, and only the changed one is sent.
  await h.page.getByRole("row").filter({ hasText: "Synthetic 3" }).click();
  await expect(h.page.getByRole("textbox", { name: `Head C (${t("importSheet.exit.day_after")})` })).toHaveValue("2026-02-28");
  await h.page.getByRole("textbox", { name: "Head D" }).fill("2026-02-27");
  await h.page.getByRole("button", { name: t("importReview.cells.save") }).click();
  expect(await saved(2)).toEqual({ k3: { "exit_date:D": "2026-02-27" } });

  // A date that was no exit: the last working day is typed beside the file.
  await groups.getByRole("row").filter({ hasText: "Head E" }).click();
  await h.page.getByRole("row").filter({ hasText: "Synthetic 4" }).click();
  await h.page.getByRole("textbox", { name: t("importSheet.exit.last_day") }).fill("2026-11-30");
  await h.page.getByRole("button", { name: t("importReview.cells.save") }).click();
  expect(await saved(3)).toEqual({ k4: { exit_date: "2026-11-30" } });
}, 60_000);
