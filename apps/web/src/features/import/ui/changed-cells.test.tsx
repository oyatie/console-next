// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import type { ImportDryRun, ImportRow } from "../domain/contract";
import { ChangedCells } from "./changed-cells";

vi.mock("@tanstack/react-router", () => ({ Link: ({ to, params, children }: { to: string; params?: { id: string }; children: ReactNode }) => <span data-to={to.replace("$id", params?.id ?? "")}>{children}</span> }));
beforeAll(() => loadCatalog("ko"));

test("a change another procedure owns is tagged with that procedure's own sentence", () => {
  const row = { source_key: "k2", employee_id: "e-2", sheet: "SheetA", row: 2, name: "Kim", outcome: "unchanged", deferred: [{ field: "org_unit", from: "HR", to: "Sales", route: "lifecycle_transfer" }] } as ImportRow;
  const dry = { rows: [row], unchanged_rows: 1, review: { blocking: 0 } } as unknown as ImportDryRun;
  const out = renderToStaticMarkup(<ChangedCells dry={dry} />);
  expect(out).toContain(`>${t("import.route.lifecycle_transfer")}</span>`);
  expect(out).toContain('<span data-to="/people/e-2">Kim</span>');
});
