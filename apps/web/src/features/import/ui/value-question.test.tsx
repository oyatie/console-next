// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { loadCatalog, t } from "@console/i18n";
import type { ImportDryRun, ReviewItem } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { valueGroups } from "../domain/values";
import { DryRunStep } from "./dryrun-step";
import { candidateBasisLabel } from "../present";
import { CellRepairControl, ExitAnswer, ValuePick } from "./resolve-controls";

const read = vi.hoisted(() => ({ entities: undefined as object | undefined }));
vi.mock("@tanstack/react-query", async (original) => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: () => ({ data: read.entities }),
}));

// A legal entity name asked on two rows is one question: the open answer covers both rows and says so.

beforeAll(() => loadCatalog("ko"));
const noop = () => undefined;
const ask = (id: string, row: number): ReviewItem => ({
  id, reason: "company_unconfirmed", blocking: false, sheet: "S1", row, field: "company", value: "Synthetic Co", rows: 1,
  candidates: [{ id: "w1", name: "Synthetic Co", basis: "alias" }] as ReviewItem["candidates"],
  resolution: { decision: "company_map", key: "synthetic co", choices: [] },
});
const dry = {
  run_id: "run-1", input_rows: 2, candidate_rows: 2, preserved_rows: 0,
  insert_candidates: 2, update_candidates: 0, unchanged_rows: 0, excluded_rows: 0, unsettled_rows: 0,
  companies: [], org_unit_bound_rows: 2, org_unit_unbound_rows: 0, unresolved_org_units: [],
  dry_run_digest: "a".repeat(64), decisions: {}, remembered: [], auto_mapped: [],
  employment_type_empty_rows: 0, unplaced: { rows: 0, by_reason: {} }, phone_unstored_rows: 0,
  review: { count: 2, blocking: 0, items: [ask("S1:2#company", 2), ask("S1:3#company", 3)], groups: [] },
  rows: [2, 3].map((row) => ({ source_key: `S1:${row}`, sheet: "S1", row, name: `Synthetic ${row}`, outcome: "insert" })),
} as unknown as ImportDryRun;
const client = () => new QueryClient();

test("the console's open value question covers every row with its answer key", () => {
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client()}>
      <DryRunStep picks={initialPicks()} onPicks={noop} dry={dry} onDryRun={noop} onApplied={noop} onJob={noop} onExpired={noop} onSheets={noop} onRestart={noop}
        consoleShell={(parts) => <i data-rows={parts.currentItem?.rows} />} />
    </QueryClientProvider>,
  );
  expect(html).toContain('data-rows="2"');
});

test("the confirm button names how many rows one click confirms", () => {
  const item = valueGroups(dry)[0]!.rows[0]!.item;
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client()}>
      <ValuePick kind="company" text="synthetic co" picks={initialPicks()} busy={false} onResolve={noop} item={item} />
    </QueryClientProvider>,
  );
  expect(html).toContain(t("importReview.company.confirm", { count: 2 }));
});

test("two places of one name are told apart by the legal entity", () => {
  const entity = (name: string, id: string) => ({ id: name, closed_on: null, current: { name }, workplaces: [{ id, closed_on: null, current: { name: "Head Office" } }] });
  read.entities = { items: [entity("Acme", "w1"), entity("Borealis", "w2"), entity("Borealis", "w3")] };
  const candidates = [["w1", "Head Office"], ["w2", "Head Office"], ["w3", "Head Office 2"]].map(([id, name]) => ({ id, name, basis: "same_name" })) as ReviewItem["candidates"];
  const item: ReviewItem = { ...ask("S1:2#workplace", 2), reason: "workplace_unmapped", field: "workplace", value: "Head Office", candidates };
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client()}>
      <ValuePick kind="workplace" text="Head Office" picks={initialPicks()} busy={false} onResolve={noop} item={item} />
    </QueryClientProvider>,
  );
  const near = html.split("<button").filter((button) => button.includes(candidateBasisLabel("same_name"))).map((button) => button.replace(/^[^>]*>/, "").split(" <span")[0]);
  expect(near).toEqual(["Head Office (Acme)", "Head Office (Borealis)", "Head Office 2"]);
});

test("an exit date is typed under the heading of the column it is read as, and two that differ are not filled in", () => {
  const box = (item: Partial<ReviewItem>) => renderToStaticMarkup(
    <QueryClientProvider client={client()}>
      <CellRepairControl item={{ ...ask("S1:2#exit", 2), field: "exit_date", value: undefined, ...item }} row={dry.rows[0]!} field="exit_date" runId="run-1" picks={initialPicks()} busy={false} onDryRun={noop} onExpired={noop} />
    </QueryClientProvider>,
  );
  expect(box({ reason: "invalid_date", source_column: "Synthetic left" })).toContain("Synthetic left");
  const differ = box({ reason: "exit_dates_differ", value: "2026-02-28, 2026-03-31" });
  expect(differ).toContain(t("import.target.exit_date"));
  expect(differ).not.toContain("2026-02-28");
});

test("an answered exit date shows its answer, for everybody under the heading and for the one person", () => {
  const exit = (row: number): ReviewItem => ({
    id: `S1:${row}#exit`, reason: "exit_answered", blocking: false, sheet: "S1", row, field: "exit_date", value: "2026-03-31", rows: 1,
    source_column: "Insurance ended", resolution: { decision: "exit_map", key: "Insurance ended", choices: ["last_day"] },
  });
  const answered = { ...dry, decisions: { exit_map: { "Insurance ended": null }, exit_rows: { "S1:3": "last_day" } }, review: { ...dry.review, items: [exit(2), exit(3)] } } as ImportDryRun;
  const html = renderToStaticMarkup(<ExitAnswer item={exit(3)} row={dry.rows[1]!} dry={answered} picks={initialPicks()} busy={false} onResolve={noop} />);
  const pressed = [...html.matchAll(/<button[^>]*aria-pressed="true"[^>]*>(.*?)<\/button>/g)].map((button) => button[1]!.replace(/<[^>]*>/g, ""));
  expect(pressed).toEqual([t("importValues.exit.stays"), t("importValues.exit.last_day")]);
  expect(html.match(/<button/g)).toHaveLength(4);
});
