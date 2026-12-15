// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { loadCatalog, t } from "@console/i18n";
import type { ImportDryRun } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { DryRunStep } from "./dryrun-step";

// During setup the dry run says what the apply adds for the organisation: a summary, not a question.

beforeAll(() => loadCatalog("ko"));
const noop = () => undefined;
const dry = {
  run_id: "run-1", input_rows: 1, candidate_rows: 1, preserved_rows: 0,
  insert_candidates: 1, update_candidates: 0, unchanged_rows: 0, excluded_rows: 0, unsettled_rows: 0,
  companies: [], org_unit_bound_rows: 1, org_unit_unbound_rows: 0, unresolved_org_units: [],
  dry_run_digest: "a".repeat(64), decisions: {}, remembered: [], auto_mapped: [],
  employment_type_empty_rows: 0, unplaced: { rows: 0, by_reason: {} }, phone_unstored_rows: 0,
  setup_creates: { legal_entities: 2, workplaces: 2, departments: 3 },
  review: { count: 0, blocking: 0, items: [], groups: [] },
  rows: [{ source_key: "S1:2", sheet: "S1", row: 2, name: "Synthetic Person", outcome: "insert" }],
} as unknown as ImportDryRun;
const html = (d: ImportDryRun) => renderToStaticMarkup(
  <QueryClientProvider client={new QueryClient()}>
    <DryRunStep picks={initialPicks()} onPicks={noop} dry={d} onDryRun={noop} onApplied={noop} onJob={noop} onExpired={noop} onSheets={noop} onRestart={noop} />
  </QueryClientProvider>,
);

test("the dry run counts the legal entities, workplaces and departments the apply adds", () => {
  const summary = t("import.apply.setupCreates", { entities: 2, workplaces: 2, departments: 3 });
  expect(html(dry)).toContain(summary);
  expect(html({ ...dry, setup_creates: undefined })).not.toContain(t("import.apply.setupCreates", { entities: 0, workplaces: 0, departments: 0 }).slice(0, 4));
});

// Before go-live a row nobody settled is left out and the rest apply: the triage never says it blocks while nothing does.
test("error rows that block nothing are counted as left out, not as blocking", () => {
  const shell = (d: ImportDryRun) => renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <DryRunStep picks={initialPicks()} onPicks={noop} dry={d} onDryRun={noop} onApplied={noop} onJob={noop} onExpired={noop} onSheets={noop} onRestart={noop} consoleShell={(p) => p.body} />
    </QueryClientProvider>,
  );
  const refused = { source_key: "S1:3", sheet: "S1", row: 3, name: "Synthetic Other", outcome: "refused", refusal_code: "rrn_mod11_invalid" };
  const held = { ...dry, rows: [...dry.rows, refused] } as unknown as ImportDryRun;
  expect(shell(held)).toContain(t("import.triage.held"));
  expect(shell(held)).not.toContain(t("import.triage.blocker"));
  const blocked = { ...held, review: { ...dry.review, count: 1, blocking: 1 } } as unknown as ImportDryRun;
  expect(shell(blocked)).toContain(t("import.triage.blocker"));
});
