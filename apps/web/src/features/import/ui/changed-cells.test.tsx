// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import type { ImportDryRun, ImportRow } from "../domain/contract";
import { ChangedCells } from "./changed-cells";

beforeAll(() => loadCatalog("ko"));

test("a change another procedure owns is tagged with that procedure's own sentence", () => {
  const row = { source_key: "k2", sheet: "SheetA", row: 2, name: "Kim", outcome: "unchanged", deferred: [{ field: "org_unit", from: "HR", to: "Sales", route: "lifecycle_transfer" }] } as ImportRow;
  const dry = { rows: [row], unchanged_rows: 1, review: { blocking: 0 } } as unknown as ImportDryRun;
  const out = renderToStaticMarkup(<ChangedCells dry={dry} />);
  expect(out).toContain(`>${t("import.route.lifecycle_transfer")}</span>`);
});
