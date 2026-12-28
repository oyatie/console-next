// The people a roster selection hands to the bulk workspace (spec E6): id → the name seen when picked, kept in
// memory between the roster and /people/bulk. memory only; a reload empties it and the page says how to
// pick again (a server-materialized selection, backend-followups EMP-UI, would make it a link).
import { useSyncExternalStore } from "react";
import { NO_SELECTION, type Selection } from "../../../ui/long-table/selection";
import { signedInAccount } from "../api/bulk-receipt";
import type { GridKey } from "../domain/grid";

let picked: ReadonlyMap<string, string> = new Map();
let column: GridKey | undefined;
/** Where the roster's ticks are: with a workspace, or spent, because something was saved for them. Neither: the roster has them itself. */
let ticks: { by: string | undefined; spent: boolean } | null = null;
const listeners = new Set<() => void>();

export const bulkSelection = {
  /** `field`: the one column to fill, when they were picked for what they are missing. */
  set: (m: ReadonlyMap<string, string>, field?: GridKey) => ((picked = new Map(m)), (column = field), (ticks = null), listeners.forEach((l) => l())),
  column: () => column,
  /** Hands the people ticked in the roster to a workspace. */
  hand: (m: ReadonlyMap<string, string>) => (bulkSelection.set(m), void (ticks = { by: signedInAccount(), spent: false })),
  /** The ticks the roster opens with, whichever way back was taken: the same people until something is saved for them, then nobody. */
  ticks: (): Selection | undefined => (!ticks || ticks.by !== signedInAccount() ? undefined : ticks.spent ? NO_SELECTION : { kind: "ids", ids: new Set(picked.keys()) }),
  spend: () => void (ticks && (ticks = { ...ticks, spent: true })),
  /** The roster's ticks changed there: they are its own again. */
  release: () => void (ticks = null),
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
