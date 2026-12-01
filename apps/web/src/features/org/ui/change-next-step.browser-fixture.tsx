// SPDX-License-Identifier: LicenseRef-Proprietary
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { i18n, loadCatalog } from "@console/i18n";
import { ChangeNextStep } from "./change-next-step";
import "../../../app.css";

await loadCatalog("en");
i18n.set("en");
type Detail = components["schemas"]["OrgChangeDetail"];
const step: Detail["approvalSteps"][number] = { id: "step-1", stepOrder: 1, roleKey: "hr", decision: "REJECTED", decidedByName: "Synthetic Approver", memo: "Move the date to next month" };
const rejected: Detail = {
  id: "rejected-change", code: "OC-2026-0001", kind: "REORG", status: "REJECTED",
  target: { kind: "ORG_UNIT", ref: "unit", label: "Platform team" },
  effectiveDate: "2026-12-01", reason: "Team restructure", headcount: 1, siteCount: 0, teamCount: 1,
  draftedBy: "drafter", draftedByName: "Synthetic HR", createdAt: "2026-12-01T00:10:00Z", updatedAt: "2026-12-01T00:10:00Z",
  proposal: [], approvalSteps: [step], settlementItems: [], events: [],
};
const none = () => undefined;
// `?flat` is the Console record's pane, which draws the next step without its own card and heading.
const flat = new URLSearchParams(location.search).has("flat");

/** A rejected change's next step, offered to its drafter: redraft it. */
export function Fixture() {
  return (
    <main>
      <ChangeNextStep d={rejected} s={{ kind: "redraft", step }} title="Platform team" n={{ region: none, branch: none, unit: none }} today="2026-12-01"
        hold={false} editor={null} refetch={async () => ({ data: rejected })} onNote={none} onReopen={none} onEdit={none} onPreflight={none} flat={flat} />
    </main>
  );
}
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
const router = createRouter({ routeTree: createRootRoute({ component: Fixture }), history: createMemoryHistory({ initialEntries: ["/"] }) });
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
