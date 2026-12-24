// The registrations of this tab still open to undo (spec E3 "undo", setup phase): newest first, kept in memory
// so the roster's toast outlives the sheet that made them. memory only, a reload forgets them (the
// person stays registered and is removed from the card instead); a server batch id would make them durable.
import { useSyncExternalStore } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { codeOf } from "../../../reference/crud/present";
import { onAccountChange } from "../api";
import { employeeWarningText } from "./register-text";
import { useUndoRegister } from "./use-register";

/** `missedNumber`: why the registration number typed with the person was not recorded; such a receipt stays until dismissed. `at`: where they start and when. */
type Registered = { id: string; name: string; number: string; updatedAt: string; undoable: boolean; warnings?: components["schemas"]["EmployeeCreateWarning"][]; missedNumber?: string; at?: string };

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

/**
 * The newest registration as its receipt shows it, over the form or on the roster: what it warned of, its undo in setup, and
 * how many earlier ones still miss the registration number typed with them. `onUndone`: told who was undone here.
 */
export function useLastRegistration(onUndone?: (id: string) => void) {
  const undo = useUndoRegister();
  const [r, ...earlier] = useReceipts();
  if (!r) return null;
  const drop = () => receipts.drop(r.id);
  // What was said of the person before is not said of this one; an undo still unanswered holds the next and stays in view.
  const undoError = undo.variables?.id === r.id || undo.isChecking ? undo.error : null;
  // Changed by someone since: undoing again meets the same refusal, so their record is the way left.
  const changed = codeOf(undoError) === "conflict";
  return {
    r,
    title: t("register.saved", { name: r.name, number: r.number }),
    notes: [...(r.warnings ?? []).map(employeeWarningText), ...(r.missedNumber ? [r.missedNumber] : [])],
    missed: earlier.filter((x) => x.missedNumber).length,
    drop,
    undo: r.undoable && !changed ? () => undo.mutate({ id: r.id, updatedAt: r.updatedAt }, { onSuccess: () => (drop(), onUndone?.(r.id)) }) : undefined,
    undoing: undo.isPending,
    undoError,
    undoRefusal: (code: string) => (code === "conflict" ? t("crud.bulkCancel.refusal.conflict") : undefined),
  };
}
