// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query";
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { i18n, loadCatalog } from "@console/i18n";
import { STALE_TIME_MS } from "../../../lib/freshness";
import { changeQuery } from "../api";
import { AccessMoves } from "./access-moves";
import { ChangeNextStep } from "./change-next-step";
import { ChangeSettlement } from "./change-settlement";
import { OrgChangeInlineRowActions, OrgChangeWorklistBody, OrgChangeWorklistDecisionFooter } from "./org-change-worklist";
import { OrgChangeNextStep } from "./org-change-parts";
import { useNote } from "./use-note";
import { useOrgChangeRecord } from "./use-org-change-record";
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
const search = new URLSearchParams(location.search);
const flat = search.has("flat");

/** A rejected change's next step, offered to its drafter: redraft it. */
export function Fixture() {
  return (
    <main>
      <ChangeNextStep d={rejected} s={{ kind: "redraft", step }} title="Platform team" n={{ region: none, branch: none, unit: none }} today="2026-12-01"
        hold={false} editor={null} refetch={async () => ({ data: rejected })} onNote={none} onReopen={none} onEdit={none} onPreflight={none} flat={flat} />
    </main>
  );
}
type Report = components["schemas"]["OrgChangePreflightReport"];
const checkedAs = (receipt: string, count: number): Report => ({
  computedAt: "2026-12-01T00:10:00Z", stale: false, headcount: 1, dependentsTotal: 0, blockers: [], receipt,
  warnings: [{ code: "ACCESS_ENDS", label: "Access ends", count, acknowledge: true }],
});

/** A draft whose check warns of something to confirm; checked again, it warns of more. */
function DraftFixture() {
  const [report, setReport] = useState(checkedAs("first", 1));
  const [note, setNote] = useState("");
  return (
    <main>
      <ChangeNextStep d={{ ...rejected, id: "draft-change", status: "DRAFT", approvalSteps: [] }} s={{ kind: "submit" }} title="Platform team" n={{ region: none, branch: none, unit: none }} today="2026-12-01"
        report={report} hold={false} editor={null} refetch={async () => ({ data: rejected })} onNote={(x) => setNote(x.message)} onReopen={none} onEdit={none} onPreflight={() => setReport(checkedAs("second", 2))} flat />
      <output>{note}</output>
    </main>
  );
}

/** A change to approve that closes a department, as its page reads it: the change, and apart from it what becomes of the access. */
function DecideFixture() {
  const { data: d, refetch } = useQuery(changeQuery("closing-change"));
  if (!d) return null;
  return (
    <main>
      <ChangeNextStep d={search.has("sole") ? { ...d, sole_holder_decision: { step_id: "step-1", expected_version: d.version!, payload_hash: `offer-${d.version}`, notice_count: 1, review_due_at: "2026-12-09T00:00:00Z" } } : d} s={{ kind: "decide", step: d.approvalSteps[0]!, n: 1, total: 1, prevByMe: false, withdraw: false }} title="Platform team" n={{ region: none, branch: none, unit: none }} today="2026-12-01"
        hold={false} editor={null} refetch={refetch} onNote={none} onReopen={none} onEdit={none} onPreflight={none} flat />
      <AccessMoves id={d.id} draft={false} />
      <output>{d.version}</output>
    </main>
  );
}
/** The same change in the inbox: its row, whose "Reject" opens the pane, or the pane at once. */
function InboxFixture() {
  const row = search.get("inbox") === "row";
  const [pane, setPane] = useState(!row);
  return (
    <main>
      {row && <OrgChangeInlineRowActions id="closing-change" onSelectForReject={() => setPane(true)} />}
      {pane && <><OrgChangeWorklistBody id="closing-change" /><OrgChangeWorklistDecisionFooter id="closing-change" /></>}
    </main>
  );
}
const item = (id: string, label: string, done: boolean) => ({ id, itemKey: id, label, done }) as Detail["settlementItems"][number];

/** A dissolution being settled: two items, each recorded with a note of what was done. */
function SettleFixture() {
  const { note, show } = useNote();
  const d: Detail = { ...rejected, status: "SETTLING", settlementItems: [item("keys", "Keys", !!note), item("lease", "Lease", false)] };
  return (
    <main>
      {note && <p id="change-receipt" role="status" tabIndex={-1}>{note.message}</p>}
      <ChangeSettlement d={d} refetch={async () => ({ data: d })} onNote={show} />
    </main>
  );
}

const n = { region: none, branch: none, unit: none };
/** A draft on its record: read, checked and edited there, and submitted from there. */
function RecordFixture() {
  const { data: d, refetch } = useQuery(changeQuery("record-change"));
  const st = useOrgChangeRecord(d, n, () => true);
  if (!d) return null;
  return (
    <main>
      {!st.settling && <OrgChangeNextStep d={d} st={st} n={n} refetch={refetch} flat />}
      <output>{d.reason}</output>
    </main>
  );
}

// In the inbox a read stays fresh as long as in the app; elsewhere coming back to the tab stands for a live change.
const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: search.has("inbox") ? STALE_TIME_MS : 0 } } });
const root = createRootRoute();
const app = createRoute({ getParentRoute: () => root, id: "app" });
const record = createRoute({ getParentRoute: () => app, path: "/org/changes/$id", component: RecordFixture });
const shown = createRoute({ getParentRoute: () => root, path: "/", component: search.has("inbox") ? InboxFixture : search.has("decide") ? DecideFixture : search.has("draft") ? DraftFixture : search.has("settle") ? SettleFixture : Fixture });
const router = createRouter({ routeTree: root.addChildren([shown, app.addChildren([record])]), history: createMemoryHistory({ initialEntries: [search.has("record") ? "/org/changes/record-change" : "/"] }) });
createRoot(document.getElementById("root")!).render(<QueryClientProvider client={client}><RouterProvider router={router} /></QueryClientProvider>);
