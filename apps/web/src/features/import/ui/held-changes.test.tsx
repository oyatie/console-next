// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { expect, test, vi } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { t } from "@console/i18n";
import type { ImportRow } from "../domain/contract";
import { routeLabel } from "../present";
import { heldChanges } from "../domain/changes";
import { HeldChanges } from "./held-changes";

vi.mock("@tanstack/react-router", () => ({ Link: ({ to, params, children }: { to: string; params?: { id: string }; children: ReactNode }) => <span data-to={to.replace("$id", params?.id ?? "")}>{children}</span> }));
const row = (key: string, outcome: ImportRow["outcome"], deferred: ImportRow["deferred"]) =>
  ({ source_key: key, employee_id: `id-${key}`, sheet: "S", row: 1, name: `Synthetic ${key}`, outcome, deferred }) as unknown as ImportRow;

test("the done step names every held change of an applied row and the flow that makes it", () => {
  const rows = [
    row("a", "unchanged", [{ field: "org_unit", from: "Sales", to: "Finance", route: "lifecycle_transfer" }]),
    row("b", "update", [{ field: "hire_date", from: null, to: "2024-03-04", route: "correction" }]),
    // A refused or left-out row wrote nothing, so it holds nothing back.
    row("c", "refused", [{ field: "org_unit", from: "Sales", to: "Ops", route: "lifecycle_transfer" }]),
    row("d", "insert", []),
  ];
  expect(heldChanges(rows).map((h) => [h.name, h.change.field, h.change.route])).toEqual([
    ["Synthetic a", "org_unit", "lifecycle_transfer"],
    ["Synthetic b", "hire_date", "correction"],
  ]);
  const out = renderToStaticMarkup(<HeldChanges rows={rows} />);
  expect(out).toContain(t("import.done.held", { count: 2 }));
  expect(out).toContain(routeLabel("lifecycle_transfer"));
  expect(out).toContain("Sales → Finance");
  expect(out).toContain('<span data-to="/people/id-a">Synthetic a</span>');
  expect(renderToStaticMarkup(<HeldChanges rows={[row("d", "insert", [])]} />)).toBe("");
});

test("a held value that is never sent here is a dash, not a blank", () => {
  const out = renderToStaticMarkup(<HeldChanges rows={[row("a", "unchanged", [{ field: "address", from: null, to: null, route: "own_record" }])]} />);
  expect(out).toContain("— → —");
  expect(out).toContain(routeLabel("own_record"));
  expect(out).not.toContain(t("import.rows.blank"));
});
