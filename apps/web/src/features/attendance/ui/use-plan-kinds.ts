// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMemo } from "react";
import { cellKey } from "../domain/grid";

type Row = { employee_id: string } & (
  { cells: readonly { date: string; plan_kind: string }[] } | { day: { plan: { kind: string } } }
);

/** Live plans indexed once per payload, shared by draft validation and the save dock. */
export function usePlanKinds(rows: readonly Row[], date?: string) {
  return useMemo(() => {
    const kinds = new Map<string, string>();
    for (const row of rows) {
      if ("cells" in row) for (const cell of row.cells) kinds.set(cellKey(row.employee_id, cell.date), cell.plan_kind);
      else if (date) kinds.set(cellKey(row.employee_id, date), row.day.plan.kind);
    }
    return (key: string) => kinds.get(key);
  }, [rows, date]);
}
