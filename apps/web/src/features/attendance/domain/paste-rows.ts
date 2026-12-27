// SPDX-License-Identifier: LicenseRef-Proprietary
// Whose the rows of a pasted sheet are. Only an employee number names a person. A row without one goes on with the person
// above it, until a title comes back that this person already has: that is somebody else, and the sheet does not say who.
import type { PasteBlock } from "./paste-dates";
import { breakOf, isTotal, sideOf, titleKey } from "./paste-titles";

/** `r`: the person's row in the grid, when they are on it. `total`: the row adds up others. */
export type Who = { number: string; name: string; department: string; r: number | undefined; total: boolean };
export type SheetRow = {
  who: Who; title: string; side: "in" | "out" | null;
  /** The row names its person by number. */
  numbered: boolean;
  /** Its values on the days on screen, and every value of the row. */
  values: { date: string; value: string }[]; all: string[];
  /** What the sheet's own total column says, "" without one. */
  total: string;
  /** The days its block has for this person. */
  days: readonly string[];
};

export const employeeKey = (value: string) => value.normalize("NFKC").trim();

export function readRows(blocks: readonly PasteBlock[], byNumber: ReadonlyMap<string, number>): SheetRow[] {
  const people = new Map<string, Who>(), out: SheetRow[] = [];
  for (const block of blocks) {
    let who: Who | null = null, titles = new Set<string>();
    const totals = block.others.filter((o) => isTotal(o.title)), dates = block.days.map((d) => d.date);
    for (const row of block.rows) {
      const at = (col: number) => row[col]?.trim() ?? "";
      const number = employeeKey(at(block.id)), name = at(block.name), title = at(block.role), all = block.dayCols.map(at).filter(Boolean);
      // A person may have several breaks under one title.
      const again = title !== "" && titles.has(titleKey(title)) && !breakOf(title);
      if (number || !who || (name && name !== who.name) || again) {
        // Above the first person stand titles, unless they hold something that can be entered.
        if (!who && !number && !name && !title && !all.some((x) => /\d/.test(x))) continue;
        who = (number && people.get(number)) || { number, name, department: at(block.department), r: byNumber.get(number), total: isTotal(number || name) };
        if (number) people.set(number, who);
        titles = new Set();
      }
      if (title) titles.add(titleKey(title));
      out.push({
        who, title, side: sideOf(title), numbered: number !== "", all, days: dates,
        values: block.days.map(({ col, date }) => ({ date, value: at(col).replace(/\s*[\r\n]\s*/g, " ") })).filter((x) => x.value),
        total: totals.map(({ col }) => at(col)).find(Boolean) ?? "",
      });
    }
  }
  return out;
}
