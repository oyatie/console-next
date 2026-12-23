// The registrations of this tab still open to undo (spec E3 "undo", setup phase): newest first, kept in memory
// so the roster's toast outlives the sheet that made them. memory only, a reload forgets them (the
// person stays registered and is removed from the card instead); a server batch id would make them durable.
import { useSyncExternalStore } from "react";
import type { components } from "@console/api/schema";
import { onAccountChange } from "../api";

/** `missedNumber`: why the registration number typed with the person was not recorded; such a receipt stays until dismissed. `at`: where they start and when. */
export type Registered = { id: string; name: string; number: string; updatedAt: string; undoable: boolean; warnings?: components["schemas"]["EmployeeCreateWarning"][]; missedNumber?: string; at?: string };

let list: readonly Registered[] = [];
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());

export const receipts = {
  push: (r: Registered) => ((list = [r, ...list.filter((x) => x.id !== r.id)].filter((x, i) => i < 5 || x.missedNumber)), emit()),
  drop: (id: string) => ((list = list.filter((x) => x.id !== id)), emit()),
  clear: () => ((list = []), emit()),
  /** Dismisses the earlier registrations whose number was not recorded (the newest keeps its own receipt). */
  dropMissed: () => ((list = list.filter((x, i) => i === 0 || !x.missedNumber)), emit()),
};
// Another account never sees who this one registered.
onAccountChange(receipts.clear);

export const useReceipts = () =>
  useSyncExternalStore(
    (l) => (listeners.add(l), () => void listeners.delete(l)),
    () => list,
    () => list,
  );
