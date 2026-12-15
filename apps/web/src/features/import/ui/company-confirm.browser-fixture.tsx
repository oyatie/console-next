// SPDX-License-Identifier: LicenseRef-Proprietary
/* oxlint-disable react/jsx-no-literals -- Browser-only component fixture. */
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import { loadCatalog } from "@console/i18n";
import { queryDefaults } from "../../../lib/react/query-defaults";
import type { ImportDryRun, ReviewItem } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { ReviewResolve } from "./review-resolve";

await loadCatalog("en");
const client = new QueryClient({ defaultOptions: { queries: { ...queryDefaults, retry: false } } });
const entity = (n: number, basis: string) => ({ id: `00000000-0000-4000-8000-00000000000${n}`, name: `Synthetic Entity ${n}`, alias: null, basis });
const candidates = {
  one: [entity(1, "alias")],
  number: [entity(1, "registration_number")],
  two: [entity(1, "alias"), entity(2, "alias")],
  none: [],
}[new URLSearchParams(location.search).get("candidates") ?? "none"]!;
const item = {
  id: "sheet:Roster#company_unconfirmed", reason: "company_unconfirmed", blocking: true, sheet: "Roster", cell: "D2",
  field: "company", value: "Synthetic Entity 1", rows: 2, candidates, resolution: { decision: "company_map", key: "synthetic-key", choices: [] },
} as unknown as ReviewItem;

/** The file's company question, with the answers it sends shown below it. */
export function Screen() {
  const [picks, setPicks] = useState(initialPicks());
  return (
    <>
      <ReviewResolve item={item} dry={{ rows: [] } as unknown as ImportDryRun} picks={picks} busy={false} onResolve={setPicks} onSheets={() => undefined} />
      <output data-testid="answer">{JSON.stringify(picks.company_map)}</output>
    </>
  );
}

const router = createRouter({ routeTree: createRootRoute({ component: Screen }), history: createMemoryHistory() });
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
