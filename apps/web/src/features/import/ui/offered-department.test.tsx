// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { loadCatalog, t } from "@console/i18n";
import type { ImportDryRun, ImportRow, ReviewItem } from "../domain/contract";
import { initialPicks } from "../domain/steps";
import { unitToCreate } from "../domain/values";
import { RowDetail } from "./row-detail";
import { ValueTable } from "./value-table";

// A department offered for creation is the answer: neither left to choose nor said to come in unplaced.

beforeAll(() => loadCatalog("ko"));
const html = (node: ReactNode) => renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>);
const noop = () => undefined;
const item = {
  id: "unit_map#Synthetic Team@site", reason: "unit_to_create", blocking: false, sheet: "Roster", field: "org_unit", value: "Synthetic Team", rows: 2,
  workplace_id: "site", resolution: { decision: "unit_map", key: "Synthetic Team", choices: [] },
} as unknown as ReviewItem;
const dry = { rows: [], review: { count: 0, items: [item] }, remembered: [], decisions: {} } as unknown as ImportDryRun;
const row = (workplace_id: string) =>
  ({ sheet: "Roster", row: 2, name: "Synthetic employee", outcome: "insert", unit_name: "Synthetic Team", new_person: { workplace_id } }) as ImportRow;

test("the value table says the offered department will be created and counts no open question", () => {
  const values = html(<ValueTable dry={dry} picks={initialPicks()} busy={false} sel={null} onSel={noop} onResolve={noop} onSheets={noop} />);
  expect(values).toContain(t("importValues.toCreate"));
  expect(values).toContain(t("importValues.counts", { all: 1, open: 0 }));
  expect(values).not.toContain(t("importValues.none"));
});

test("a row is placed by the offer only at the workplace the department is offered in", () => {
  expect([unitToCreate(dry, row("site")), unitToCreate(dry, row("elsewhere"))]).toEqual([true, false]);
  const detail = html(<RowDetail r={row("site")} toCreate />);
  expect(detail).toContain(t("import.rows.unitToCreate", { name: "Synthetic Team" }));
  expect(detail).not.toContain(t("import.rows.unitName", { name: "Synthetic Team" }));
});
