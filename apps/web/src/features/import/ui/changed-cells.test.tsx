// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { beforeAll, expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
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
  expect(out, "the row does not count as one that stays as it is").toContain(t("importChanges.same", { n: 0 }));
});

test("a date reads as a date, a leave by its name, and a phone with the same mask says which digits differ", () => {
  const mask = "010-••••-5678";
  const row = {
    source_key: "k", sheet: "S", row: 2, name: "A", outcome: "update", staged_facts: ["address"],
    facts: [{ field: "phone", from: mask, to: mask }, { field: "contract_end_date", from: null, to: "2028-03-03" }],
    deferred: [{ field: "leave_type", from: null, to: "CHILDCARE", route: "leave" }],
  } as unknown as ImportRow;
  const dry = { rows: [row], unchanged_rows: 0, review: { blocking: 0 } } as unknown as ImportDryRun;
  const out = renderToStaticMarkup(<ChangedCells dry={dry} />);
  expect(out).toContain(t("importChanges.phoneMiddle", { phone: mask }));
  expect(out).toContain(fmtDate("2028-03-03"));
  expect(out).toContain(t("import.leaveType.CHILDCARE" as never));
  expect(out).toContain(t("importChanges.staged"));
});

test("a first legal entity and workplace are a placement, not a correction", () => {
  const row = { source_key: "k", sheet: "S", row: 2, name: "A", outcome: "update", diff: [{ field: "company", from: null, to: "One Co" }, { field: "workplace", from: null, to: "Head office" }] } as ImportRow;
  const dry = { rows: [row], unchanged_rows: 0, review: { blocking: 0 } } as unknown as ImportDryRun;
  const out = renderToStaticMarkup(<ChangedCells dry={dry} />);
  expect(out.split(`>${t("importChanges.placed")}</span>`).length - 1).toBe(2);
  expect(out).not.toContain(`>${t("importChanges.correction")}</span>`);
});
