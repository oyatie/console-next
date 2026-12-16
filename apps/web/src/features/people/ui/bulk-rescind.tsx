import { useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { useNeedsNote } from "../../../lib/reason-codes";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { ReasonCodeField } from "../../../reference/reason/ui/reason-code-field";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { batchGone, rescindBatches } from "../api/bulk-chunks";
import { checklistRef } from "../../../reference/entity/api";
import { Composer } from "../../../ui/composer/composer";
import s from "./lifecycle.module.css";

const NOTE_MAX = 1000;
/** What each act's rescind has put back, batch by batch, kept past the dialog: closed after a refusal part way and opened again, it goes on from there. */
const undoneByAct = new Map<string, Map<string, number>>();
const undoneFor = (ids: readonly string[]) => {
  const key = ids.join(" ");
  if (!undoneByAct.has(key)) undoneByAct.set(key, new Map());
  return undoneByAct.get(key)!;
};

/**
 * Rescinds a whole bulk appointment (BW-11): every person goes back to how they stood before it, and each gets a
 * rescission row with the reason. An act recorded in several batches (one per set of up to the server's cap) is
 * rescinded batch by batch, each all or nothing. The first press asks the server which reservations it would re-check;
 * when there are some they are counted before a second press, otherwise one press rescinds.
 */
export function BulkRescind({ batches, onClose, onDone }: { batches: readonly { id: string; count: number }[]; onClose: () => void; onDone: (rescinded: number) => void }) {
  const count = batches.reduce((n, b) => n + b.count, 0);
  const undone = useRef(undoneFor(batches.map((b) => b.id)));
  // A refusal after some batches were undone: shown here, while the run itself counts as done so screens re-read.
  const [stopped, setStopped] = useState<unknown>(null);
  const [code, setCode] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [tried, setTried] = useState(false);
  const [cascades, setCascades] = useState<number | null>(null);
  const needsNote = useNeedsNote("lifecycle_cancel", code);
  // In setup a rescission asks no reason (owner): the server records its own.
  const setup = useQuery({ ...checklistRef, retry: false }).data?.phase === "SETUP";
  const missing = { code: !setup && !code, note: !setup && needsNote && !note.trim() };
  const run = useCommand({
    run: async () => {
      const ids = batches.map((b) => b.id);
      if (cascades === null) {
        const preview = await rescindBatches(ids, { reason_code: code ?? "", note: note.trim(), confirm: false }, undone.current);
        const n = preview.reduce((k, p) => k + p.cascades.length, 0);
        if (n > 0) return { n, done: 0, stopped: null };
      }
      const before = undone.current.size;
      const done = () => [...undone.current.values()].reduce((k, n) => k + n, 0);
      try {
        await rescindBatches(ids, { reason_code: code ?? "", note: note.trim(), confirm: true }, undone.current);
      } catch (e) {
        if (undone.current.size > before) return { n: 0, done: done(), stopped: e };
        throw e;
      }
      return { n: 0, done: done(), stopped: null };
    },
    invalidates: ["/api/v1/employees", "/api/v1/org-units"],
    onSuccess: (r) => (r.stopped ? setStopped(r.stopped) : r.done ? onDone(r.done) : setCascades(r.n)),
  });
  // Undone already (by someone else meanwhile): a dated batch answers 404, an applied one refuses each person's
  // event as voided. Either way nothing is left to undo, and it is said so.
  const gone = batchGone(stopped ?? run.error);
  return (
    <Composer
      title={t("bulk.rescind.title")}
      subtitle={t("bulk.rescind.subtitle", { count })}
      onClose={onClose}
      pending={run.isPending}
      notice={<CommandError error={stopped ?? run.error} own={(c) => (c === "not_found" || gone ? t("bulk.rescind.gone") : undefined)} />}
      consequence={
        <>
          <span>{batches.length > 1 ? t("bulk.rescind.consequenceBatches", { count, batches: batches.length }) : t("bulk.rescind.consequence", { count })}</span>
          {cascades ? <span className={s.interim}>{t("lifecycle.rescind.cascades", { count: cascades })}</span> : null}
        </>
      }
      action={{ kind: "appointment", mode: "revoke", count }}
      tone={"danger"}
      missing={tried ? Object.values(missing).filter(Boolean).length : 0}
      onSubmit={() => {
        setTried(true);
        if (Object.values(missing).some(Boolean)) return false;
        setStopped(null);
        run.mutate(undefined);
      }}
    >
      {!setup && <>
      <ReasonCodeField domain="lifecycle_cancel" label={t("lifecycle.rescind.reason")} value={code} onChange={(c) => (run.reset(), setCode(c))} error={tried && missing.code ? t("reason.field.missing") : undefined} />
      <Field label={t("lifecycle.rescind.note")} required={needsNote} hint={t("lifecycle.reason.count", { count: note.length, max: NOTE_MAX })} error={tried && missing.note ? t("lifecycle.reason.missing") : undefined}>
        {(p) => <TextArea {...p} maxLength={NOTE_MAX} value={note} onChange={(e) => setNote(e.target.value)} />}
      </Field>
      </>}
    </Composer>
  );
}
