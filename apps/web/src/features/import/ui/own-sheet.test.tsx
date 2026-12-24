// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import type { ImportPreview, ImportRow } from "../domain/contract";
import { routeLabel } from "../present";
import { RowDetail } from "./row-detail";
import { SheetsPanel } from "./sheets-panel";

beforeAll(() => loadCatalog("ko"));

test("people typed on the form's example sheet can be read in place, as a sheet skipped before can", () => {
  const sheet = { name: "Example", status: "skipped", source: "form", needs_confirmation: false, rows: 2 };
  const preview = { sheets: [sheet], available_targets: ["name"] } as unknown as ImportPreview;
  const html = renderToStaticMarkup(<SheetsPanel preview={preview} mapping={{}} busy={false} onRemap={() => undefined} />);
  expect(html).toContain(t("importSheet.unskip", { name: "Example" }));
  expect(html).not.toContain(t("importSheet.status.remembered"));
});

test("a held difference reads in words and says where it is done", () => {
  const r = {
    sheet: "Roster", row: 2, name: "Synthetic One", outcome: "unchanged",
    deferred: [
      { field: "workplace", from: null, to: "Plant 1", route: "placement" },
      { field: "contract_end_date", from: "2026-03-03", to: "2027-03-03", route: "lifecycle" },
      { field: "probation_end_date", from: null, to: "2024-06-03", route: "employment_type" },
      { field: "leave_type", from: null, to: "CHILDCARE", route: "former" },
      { field: "id_type", from: "RRN", to: "ARC", route: "correction" },
    ],
  } as unknown as ImportRow;
  const html = renderToStaticMarkup(<RowDetail r={r} />);
  for (const route of ["placement", "former", "employment_type"]) {
    expect(routeLabel(route)).not.toBe(route);
    expect(html).toContain(routeLabel(route));
  }
  expect(html).toContain(fmtDate("2027-03-03"));
  expect(html).toContain(t("import.leaveType.CHILDCARE"));
  expect(html).not.toMatch(/2027-03-03|CHILDCARE|>[^<]*ARC/);
});
