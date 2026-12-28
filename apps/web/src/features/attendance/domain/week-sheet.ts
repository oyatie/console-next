// SPDX-License-Identifier: LicenseRef-Proprietary
// A week from its seven day boards, workplace by workplace: who comes when.
import type { components } from "@console/api/schema";

type S = components["schemas"];
type Board = { groups: readonly { workplace_id?: string | null; name: string; rows: readonly { employee_id: string; name: string; day: S["AttendanceDay"] }[] }[] };
/** `unit`: the department, where the workplace has more than one. `days`: one a board, `undefined` where the person was not at the workplace that day. */
export type WeekRow = { id: string; name: string; unit: string; days: (S["AttendanceDay"] | undefined)[] };
export type WeekSheet = { id: string; name: string; rows: WeekRow[] };

/** Everybody on any of the boards, once for each workplace they are at, in the order the boards list them. */
export function weekSheets(boards: readonly Board[]): WeekSheet[] {
  const places = new Map<string, { name: string; rows: Map<string, WeekRow> }>();
  boards.forEach((board, i) => {
    for (const { workplace_id, name: group, rows } of board.groups) {
      const [name = "", ...unit] = group.split(" › ");
      const place = places.get(workplace_id ?? "") ?? { name, rows: new Map<string, WeekRow>() };
      places.set(workplace_id ?? "", place);
      for (const { employee_id: id, name: person, day } of rows) {
        const row = place.rows.get(id) ?? { id, name: person, unit: unit.join(" › "), days: boards.map(() => undefined) };
        row.days[i] = day;
        place.rows.set(id, row);
      }
    }
  });
  return [...places].filter(([, { rows }]) => rows.size > 0).map(([id, place]) => {
    const rows = [...place.rows.values()], several = new Set(rows.map(r => r.unit)).size > 1;
    return { id, name: place.name, rows: several ? rows : rows.map(r => ({ ...r, unit: "" })) };
  });
}
