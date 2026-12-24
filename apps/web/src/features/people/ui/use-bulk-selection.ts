// The people a roster selection hands to the bulk workspace (spec E6): id → the name seen when picked, kept in
// memory between the roster and /people/bulk. memory only; a reload empties it and the page says how to
// pick again (a server-materialized selection, backend-followups EMP-UI, would make it a link).
import { useSyncExternalStore } from "react";
import type { GridKey } from "../domain/grid";

let picked: ReadonlyMap<string, string> = new Map();
let column: GridKey | undefined;
const listeners = new Set<() => void>();

export const bulkSelection = {
  /** `field`: the one column to fill, when they were picked for what they are missing. */
  set: (m: ReadonlyMap<string, string>, field?: GridKey) => ((picked = new Map(m)), (column = field), listeners.forEach((l) => l())),
  column: () => column,
  drop: (id: string) => {
    const next = new Map(picked);
    next.delete(id);
    picked = next;
    listeners.forEach((l) => l());
  },
};

export const useBulkSelection = () =>
  useSyncExternalStore(
    (l) => (listeners.add(l), () => void listeners.delete(l)),
    () => picked,
  );
