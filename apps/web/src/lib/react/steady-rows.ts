// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";

/**
 * The rows of an open list, each where the reader first saw it, so nothing slides under the pointer when a row they
 * dealt with moves in the server's order or leaves the page. `settle` puts the server's answer in its row's place.
 * The server's order applies again once `opening` changes: another page, another version, or null while it is closed.
 * `gone` counts the rows that others took off the list; whatever stood below them has moved up.
 */
export function useSteadyRows<Row extends { id: string }>(opening: string | null, read: readonly Row[]) {
  const [kept, setKept] = useState({ opening, order: [] as readonly string[], own: {} as Readonly<Record<string, Row>>, gone: 0 });
  const list = kept.opening === opening ? kept : { opening, order: [], own: {}, gone: 0 };
  const rows = new Map([...read, ...list.order.flatMap(id => list.own[id] ?? [])].map(row => [row.id, row]));
  const order = [...new Set([...list.order, ...rows.keys()])].filter(id => rows.has(id));
  const gone = list.gone + list.order.filter(id => !rows.has(id)).length;
  if (list !== kept || order.join() !== kept.order.join()) setKept({ ...list, order, gone });
  return {
    rows: order.map(id => rows.get(id)!),
    gone,
    // An answer that arrives after another version was read says nothing about the rows now shown.
    settle: (row: Row) => setKept(now => (now.opening === opening ? { ...now, own: { ...now.own, [row.id]: row } } : now)),
  };
}
