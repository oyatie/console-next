import { useSyncExternalStore } from "react";
import type { Found } from "../domain/found";

/** The last org change made away from its record: what was done, what its check informs of, and the record (org-19). `on`: where, the chart unless said. */
export type ChangeNote = { id: string; code: string; message: string; found?: Found; tone?: "ok" | "warn" | "danger"; on?: "inbox" };

let current: ChangeNote | undefined;
const listeners = new Set<() => void>();
/** Shows (or, with nothing, clears) the receipt. One at a time: the newest replaces it. */
export function noteChange(n?: ChangeNote) {
  current = n;
  for (const l of listeners) l();
}
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};
/** The receipt that stands, if any. */
export const useChangeNote = () => useSyncExternalStore(subscribe, () => current, () => undefined);
