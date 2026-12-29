// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { loadCatalog, t } from "@console/i18n";
import type { Button } from "../../../ui/button/button";
import type { ImportDryRun } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { DryRunStep } from "./dryrun-step";

const view = vi.hoisted(() => ({ buttons: [] as Parameters<typeof Button>[0][], downloadCsv: vi.fn() }));
vi.mock("../../../ui/button/button", async (original) => {
  const actual = await original<typeof import("../../../ui/button/button")>();
  return { ...actual, Button: (p: Parameters<typeof Button>[0]) => { view.buttons.push(p); return <actual.Button {...p} />; } };
});
vi.mock("../../../lib/csv-download", () => ({ downloadCsv: view.downloadCsv }));

beforeAll(() => loadCatalog("ko"));

const noop = () => undefined;
const page = (dry: ImportDryRun) => renderToStaticMarkup(
  <QueryClientProvider client={new QueryClient()}>
    <DryRunStep picks={initialPicks()} onPicks={noop} dry={dry} onDryRun={noop} onApplied={noop} onJob={noop} onExpired={noop} onSheets={noop} onRestart={noop} />
  </QueryClientProvider>,
);
const plan = {
  run_id: "run-1", input_rows: 3, candidate_rows: 2, preserved_rows: 1,
  insert_candidates: 1, update_candidates: 0, unchanged_rows: 0, excluded_rows: 0, unsettled_rows: 1,
  companies: [], org_unit_bound_rows: 1, org_unit_unbound_rows: 0, unresolved_org_units: [],
  dry_run_digest: "a".repeat(64), decisions: {}, remembered: [], auto_mapped: [],
  employment_type_empty_rows: 0, unplaced: { rows: 0, by_reason: {} }, phone_unstored_rows: 0,
  review: { count: 1, blocking: 0, groups: [], items: [{ id: "sheet:S1#name_missing@B4", reason: "name_missing", blocking: false, sheet: "S1", row: 4, cell: "B4", rows: 1 }] },
  rows: [
    { source_key: "S1:2", sheet: "S1", row: 2, name: "Synthetic Person", outcome: "insert" },
    { source_key: "S1:3", sheet: "S1", row: 3, name: "Synthetic Other", employee_number: "E-3", outcome: "refused", refusal_code: "rrn_invalid" },
  ],
  nameless_rows: [{ sheet: "S1", row: 4, source_key: "S1:4", employee_number: "E-4", outcome: "refused", reason_code: "name_missing" }],
} as unknown as ImportDryRun;

test("the file of rows left out carries a row without a name, though the plan never held it", () => {
  const html = page(plan);
  expect(html).toContain(t("importReview.reason.name_missing"));
  const label = t("import.downloadUnresolvedCsv", { count: 2 });
  const button = view.buttons.find((props) => props.children === label);
  button?.onClick?.({} as never);
  expect(view.downloadCsv.mock.calls[0]?.[2]).toEqual([
    ["S1", 3, "S1:3", "E-3", "refused", ""],
    ["S1", 4, "S1:4", "E-4", "refused", "name_missing"],
  ]);
});

test("hours that never reach a pay run, and leave numbers of people on file, are said, and only where the file has them", () => {
  const hours = t("importReview.reason.work_period_missing"), leave = t("importReview.leaveUnstored", { count: 2 });
  const review = { count: 1, blocking: 0, groups: [], items: [{ id: "sheet:S1#work_period_missing", reason: "work_period_missing", blocking: false, sheet: "S1", rows: 1 }] };
  const read = page({ ...plan, review, leave_unstored_rows: 2 } as unknown as ImportDryRun);
  expect(read).toContain(hours);
  expect(read.split(leave)).toHaveLength(2);
  const neither = page({ ...plan, leave_unstored_rows: 0 });
  expect(neither).not.toContain(hours);
  expect(neither).not.toContain(t("importReview.leaveUnstored", { count: 0 }));
});
