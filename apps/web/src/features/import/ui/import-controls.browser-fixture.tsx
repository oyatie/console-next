// SPDX-License-Identifier: LicenseRef-Proprietary
/* oxlint-disable react/jsx-no-literals -- Browser-only component fixture. */
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { loadCatalog } from "@console/i18n";
import { queryDefaults } from "../../../lib/react/query-defaults";
import type { ImportDryRun, ImportSheet } from "../domain/contract";
import { answer, draftOf, type Answers } from "../domain/mapping";
import { initialPicks } from "../domain/steps";
import { ImportCrews } from "./import-crews";
import { NewDepartments } from "./new-departments";
import { SheetEditor } from "./sheet-editor";

await loadCatalog("en");
const client = new QueryClient({ defaultOptions: { queries: { ...queryDefaults, retry: false } } });
const dry = {
  review: { count: 1, blocking: 0, items: [{ id: "unit#unit_to_create", reason: "unit_to_create", blocking: false, sheet: "Roster", value: "Synthetic Unit", workplace_id: "00000000-0000-4000-8000-000000000001", rows: 2 }] },
  rows: [],
} as unknown as ImportDryRun;

/** The dry run's heading, the departments card and the crews card, as the import screen lays them out. */
export const Screen = () => (
  <>
    <h2 id="import-dry" tabIndex={-1}>Dry run</h2>
    <NewDepartments dry={dry} picks={initialPicks()} busy={false} onResolve={() => undefined} />
    <ImportCrews runId="00000000-0000-4000-8000-000000000003" />
  </>
);
const sheet = {
  name: "Roster", status: "needs_mapping", needs_confirmation: true, rows: 2, header_row: 1,
  columns: [{ column: "A", label: "Name", target: "name", source: "catalog", filled: 2 }, { column: "B", label: "Hired", target: "hire_date", source: "catalog", filled: 2 }],
} as ImportSheet;
/** A sheet's mapping with a hire date column, so the two-digit-year approval is offered. */
export const Sheet = () => {
  const [own, setOwn] = useState<Answers>({});
  return <SheetEditor sheet={sheet} draft={draftOf(sheet, undefined, own)} targets={["name", "hire_date"]} busy={false} onAnswer={(a) => setOwn((before) => answer(before, a))} onSave={() => undefined} />;
};

const component = new URLSearchParams(location.search).has("sheet") ? Sheet : Screen;
const router = createRouter({ routeTree: createRootRoute({ component }), history: createMemoryHistory() });
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
