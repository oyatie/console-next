import { useCallback, useEffect, useState } from "react";
import { t } from "@console/i18n";
import { modHint } from "../../../lib/mod-hint";
import { failureText } from "../../../lib/refusal";
import { useCommand } from "../../../lib/react/command";
import { Button } from "../../../ui/button/button";
import { Kbd } from "../../../ui/kbd/kbd";
import { useKeys } from "../../../lib/react/use-keys";
import { Toast } from "../../../ui/toast/toast";
import { correctEmployee, isStale, type CorrectionChanges } from "../api";
import type { FieldConflict } from "./inline-conflict";
import { changedBy, conflictHead } from "../present";
import type { Card } from "./use-card";

/** The ledger reason of a quick edit (Class I): the change itself is the record, with no reason asked. */
const QUICK = "QUICK_EDIT";
/** How long the receipt offers undo (spec §1.4; UNVERIFIED design default). */
const UNDO_MS = 10_000;

/**
 * `at`: the version the editor opened on, or the one the pressed row was read at; once saved, the version the save made.
 * `press`: nothing was typed (a removal, an undo), so a lost race is told and asks nothing.
 */
type Edit = { field: string; changes: CorrectionChanges; undo: CorrectionChanges; at: string; press?: boolean };

/**
 * quick edit (Class I): the value is sent at once and shown as sending (a gutter tick, no layout shift) until the
 * server answers; then a receipt with undo ⌘Z for ten seconds, which writes the old value back as its own
 * ledgered correction, unless somebody has changed it since. A refusal keeps nothing and says why.
 */
export function useQuick(c: Card) {
  const [last, setLast] = useState<{ edit: Edit; at: number } | null>(null);
  const [pending, setPending] = useState<Edit | null>(null);
  const run = useCommand({
    run: (x: Edit) => correctEmployee(c.e.id, x.at, x.changes, QUICK),
    invalidates: ["/api/v1/employees"],
    settle: true,
    onSuccess: (out, x) => {
      setPending(null);
      setLast({ edit: { ...x, at: out.updated_at }, at: Date.now() });
    },
  });
  const send = (x: Edit) => {
    run.reset();
    setPending(x);
    run.mutate(x);
  };
  const save = (field: string, changes: CorrectionChanges, undo: CorrectionChanges, at: string) => send({ field, changes, undo, at });
  const remove = (field: string, changes: CorrectionChanges, undo: CorrectionChanges, at: string) => send({ field, changes, undo, at, press: true });
  // An edit of a masked field carries no old value: nothing to write back.
  const undoable = last !== null && Object.keys(last.edit.undo).length > 0;
  const undo = () => {
    if (!last || !undoable) return;
    const { field, changes, undo: back, at } = last.edit;
    setLast(null);
    send({ field, changes: back, undo: changes, at, press: true });
  };
  // ⌘Z / Ctrl+Z outside a field undoes the last receipt (inside a field it is the text's own undo).
  useKeys({ "quick.undo": undo });
  useEffect(() => {
    if (!last) return;
    const id = setTimeout(() => setLast(null), UNDO_MS - (Date.now() - last.at));
    return () => clearTimeout(id);
  }, [last]);
  const dismiss = useCallback(() => setLast(null), []);
  // E12-conflict: someone changed this field first. Nothing was overwritten; the field itself asks (InlineConflict).
  const lost = run.isError && isStale(run.error) && pending ? pending : null;
  const stale = lost?.press ? null : lost;
  const conflictFor = (field: string): FieldConflict | undefined =>
    stale?.field === field
      ? { mine: String(Object.values(stale.changes)[0] ?? ""), head: conflictHead(run.error, field), onKeep: () => run.mutate({ field: stale.field, changes: stale.changes, undo: {}, at: c.at }), onTheirs: () => (run.reset(), setPending(null)) }
      : undefined;
  const toast = run.isPending ? (
    <Toast state="sending">{t("empCard.quick.sending", { field: pending?.field ?? "" })}</Toast>
  ) : stale ? null : run.isError ? (
    <Toast state="error" actions={<Button variant="ghost" onClick={() => run.reset()}>{t("empCard.quick.dismiss")}</Button>}>{t(lost ? "empCard.quick.left" : "empCard.quick.failed", { field: pending?.field ?? "" })} · {lost ? changedBy(run.error) : failureText(run.error)}</Toast>
  ) : last ? (
    <Toast state="done" actions={undoable && <Button variant="ghost" aria-keyshortcuts="Meta+Z Control+Z" onClick={undo}>{t("empCard.quick.undo")} <Kbd keys={modHint("Z")} /></Button>}>{t("empCard.quick.done", { field: last.edit.field })}</Toast>
  ) : null;
  return { save, remove, pending: run.isPending ? pending : null, toast, dismiss, conflictFor };
}
export type Quick = ReturnType<typeof useQuick>;
