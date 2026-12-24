// The registrations of this tab still open to undo (spec E3 "undo", setup phase): newest first, kept in memory
// so the roster's toast outlives the sheet that made them. memory only, a reload forgets them (the
// person stays registered and is removed from the card instead); a server batch id would make them durable.
import { useEffect, useSyncExternalStore } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { announce } from "../../../lib/react/announce";
import { useOnline } from "../../../lib/react/use-online";
import { onAccountChange } from "../api";
import type { RunRow } from "./register-run-table";
import { employeeWarningText } from "./register-text";
import { useUndoRegister } from "./use-register";

/** `missedNumber`: why the registration number typed with the person was not recorded; such a receipt stays until dismissed. `at`: where they start and when. `changed`: by someone since, so undoing is refused. */
type Registered = { id: string; name: string; number: string; updatedAt: string; undoable: boolean; warnings?: components["schemas"]["EmployeeCreateWarning"][]; missedNumber?: string; at?: string; changed?: boolean };

let list: readonly Registered[] = [];
/** The people of the run under way, beside its page: an undo goes on when the page is left, and tells their rows. */
let rows: readonly RunRow[] = [];
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());

export const receipts = {
  push: (r: Registered) => ((list = [r, ...list.filter((x) => x.id !== r.id)].filter((x, i) => i < 5 || x.missedNumber)), emit()),
  drop: (id: string) => ((list = list.filter((x) => x.id !== id)), emit()),
  clear: () => ((list = []), emit()),
  /** Dismisses the earlier registrations whose number was not recorded (the newest keeps its own receipt). */
  dropMissed: () => ((list = list.filter((x, i) => i === 0 || !x.missedNumber)), emit()),
};
export const run = {
  add: (r: Omit<RunRow, "n">) => ((rows = [...rows, { ...r, n: rows.length + 1 }]), emit()),
  /** Where the undo of one stands, wherever it was pressed. Whoever is undone or found changed stays so, also where a second undo of them is refused or lost. */
  tell: (id: string, undo: RunRow["undo"], why?: RunRow["why"]) => {
    const row = rows.find((x) => x.id === id);
    const name = (row ?? list.find((x) => x.id === id))?.name;
    if (undo === "done" && name && row?.undo !== "done") announce(t("crud.person.cancelled", { name }));
    if (undo === "done") list = list.filter((x) => x.id !== id);
    if (undo === "changed") list = list.map((x) => (x.id === id ? { ...x, changed: true } : x));
    rows = rows.map((x) => (x.id !== id || x.undo === "done" || (x.undo === "changed" && undo !== "done") ? x : { ...x, undo, why }));
    emit();
  },
};
// Another account never sees who this one registered.
onAccountChange(() => ((rows = []), receipts.clear()));

const subscribe = (l: () => void) => (listeners.add(l), () => void listeners.delete(l));
export const useReceipts = () => useSyncExternalStore(subscribe, () => list, () => list);
export function useRunRows() {
  // Left, the run ends, unless an undo is still on: whoever comes back finds what became of it.
  useEffect(() => () => { if (!rows.some((r) => r.undo === "sent")) rows = []; }, []);
  return useSyncExternalStore(subscribe, () => rows, () => rows);
}

/**
 * The newest registration as its receipt shows it, over the form or on the roster: what it warned of, its undo in setup, and
 * how many earlier ones still miss the registration number typed with them. `listed`: the run beside it says who was changed.
 */
export function useLastRegistration(listed = false) {
  const online = useOnline();
  const undo = useUndoRegister(run.tell);
  const [r, ...earlier] = useReceipts();
  if (!r) return null;
  // What was said of the person before is not said of this one; an undo still unanswered holds the next and stays in view.
  const undoError = undo.isChecking || (undo.variables?.id === r.id && !r.changed) ? undo.error : null;
  // Changed by someone since: undoing again meets the same refusal, so their record is the way left.
  const undoable = r.undoable && !r.changed;
  return {
    r,
    title: t("register.saved", { name: r.name, number: r.number }),
    notes: [...(r.warnings ?? []).map(employeeWarningText), ...(r.missedNumber ? [r.missedNumber] : []), ...(r.changed && !listed ? [t("crud.bulkCancel.refusal.conflict")] : [])],
    missed: earlier.filter((x) => x.missedNumber).length,
    drop: () => receipts.drop(r.id),
    // Offline a press would wait, and delete the person whenever the connection is back.
    undo: undoable ? () => { if (online) undo.mutate({ id: r.id, updatedAt: r.updatedAt }); } : undefined,
    undoWhy: undoable && !online && !undo.isPending ? t("register.run.undoOffline") : undefined,
    undoing: undo.isPending,
    undoError,
  };
}
