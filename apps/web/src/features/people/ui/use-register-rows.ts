// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useSyncExternalStore } from "react";
import { onAccountChange } from "../api";
import type { RunRow } from "./register-run-table";
import { receipts } from "./use-register-receipts";

// The people of the run under way, in memory beside its page: an undo goes on when the page is left, and tells their rows.
let rows: readonly RunRow[] = [];
const listeners = new Set<() => void>();
const put = (next: readonly RunRow[]) => { rows = next; listeners.forEach((l) => l()); };
// Another account never sees who this one registered.
onAccountChange(() => put([]));

export const run = {
  add: (r: Omit<RunRow, "n">) => put([...rows, { ...r, n: rows.length + 1 }]),
  /** Where the undo of one stands. Whoever is undone stays so, also where a second undo of them is refused or lost. */
  tell: (id: string, undo: RunRow["undo"], why?: RunRow["why"]) => {
    if (undo === "done") receipts.drop(id);
    put(rows.map((r) => (r.id !== id || r.undo === "done" ? r : { ...r, undo, why })));
  },
};

export function useRunRows() {
  // Left, the run ends, unless an undo is still on: whoever comes back finds what became of it.
  useEffect(() => () => { if (!rows.some((r) => r.undo === "sent")) put([]); }, []);
  return useSyncExternalStore((l) => (listeners.add(l), () => void listeners.delete(l)), () => rows, () => rows);
}
