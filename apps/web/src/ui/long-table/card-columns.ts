// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";

type CardRole = "title" | "status" | "fact" | "action" | "omit";
/**
 * Narrow cards infer title/facts; explicit roles preserve stronger hierarchy or omit secondary detail. `cardName` marks
 * the title that names the card (its lead and its row header's name) when another row header follows it.
 */
export type CardColumn = { card?: CardRole; cardHeader?: ReactNode; rowHeader?: boolean; wide?: boolean; cardName?: boolean };

/** The title that names a card: the one marked, else the last row header (a name after its number), else the first title. */
export const cardTitle = <C extends CardColumn>(columns: readonly C[], roles: readonly CardRole[]) =>
  columns.find(column => column.cardName)
  ?? columns.findLast((column, index) => column.rowHeader && roles[index] === "title")
  ?? columns.find((_column, index) => roles[index] === "title");

/** Existing row headers identify a card; callers explicitly mark secondary columns they omit. */
export function cardRoles(columns: readonly CardColumn[]): CardRole[] {
  return columns.map((column, index) => {
    const role = column.card ?? (column.rowHeader || index === 0 ? "title" : column.wide ? "omit" : "fact");
    return role;
  });
}
