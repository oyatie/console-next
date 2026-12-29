import { useRef, useState } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { ORG_READS } from "../../../reference/org/api";
import { failureOf, problemOf, type BulkRequest } from "../api";
import { changesOf, hasMoved } from "../api/bulk-changes";
import { commitInChunks, type CommitKeys } from "../api/bulk-chunks";
import type { Row } from "../domain/bulk";
import { linesOf } from "../domain/bulk-lines";
import { bulkSelection } from "./use-bulk-selection";

/** A bulk commit's contract still names the statements; the server asks for none. */
const NO_ACKS = { korean_labor_law_ack: false, payroll_cutoff_ack: false, retirement_settlement_ack: false, privacy_notice_ack: false };

/** `stays`: how many keep their present department, which an order of a later day gave them. */
export type Recorded = { ids: string[]; count: number; stays: number; scheduled: boolean; batchId: string };
export type Refusal = { code: string; message: string };
type Lines = ReturnType<typeof linesOf>;
type People = ReadonlyMap<string, components["schemas"]["Employee"]>;
/** `shown`: each person's record as the screen showed it when the order was given. */
type Send = { lines: Lines; intent: "TRANSFER" | "PROMOTE"; shown: People };

const STALE = "stale_record";

/**
 * Records a bulk transfer or promotion through the caller's change set (BW-38), in sets of up to the server's cap: the
 * server-side draft holds one line per person, against the record in `rows`, and each commit records its lines as one
 * batch, all or nothing, under one key per exact chunk. A send stops at the first set that fails: a person who changed
 * since `rows` showed them refuses it (`stale_record`), one the rules refuse refuses it too (`bulk_lifecycle_refused`);
 * both name the people. The rows are read again after either, `refused` says what changed, and sending again is a new
 * order. A commit with no answer locks the form until `resume` checks it (the same set and key again) and sends the rest.
 */
export function useBulkCommand(rows: readonly Row[], onAllDone: (recorded: Recorded[]) => void) {
  const keys = useRef<CommitKeys>(new Map());
  const [busy, setBusy] = useState(false);
  const [recorded, setRecorded] = useState<Recorded[]>([]);
  const [refused, setRefused] = useState<ReadonlyMap<string, Refusal>>(new Map());
  const [left, setLeft] = useState<{ failed: { items: Lines; error: unknown } | null; unsent: Lines; send?: Send }>({ failed: null, unsent: [] });
  // Every batch recorded on this screen: a send that stopped part way is finished by a later one.
  const all = useRef<Recorded[]>([]);
  const run = useCommand({
    // No lifecycle act needs an acknowledgement (BW-11 A13); the commit body still carries the four, unset.
    run: ({ lines, intent, shown }: Send) => commitInChunks(lines, intent, NO_ACKS, keys.current, (id, now) => hasMoved(shown.get(id), now)),
    // Unit members and headcounts change with a transfer, and so does a dissolution's preflight.
    invalidates: ["/api/v1/employees", "/api/v1/change-sets", ...ORG_READS],
    // The command's own success, which still runs when the sheet closed mid-send, so the receipt is never lost; a
    // command that could not start (nothing reached the server) is shown from `run.error`.
    onSuccess: (out, send) => {
      if (out.answers.length) bulkSelection.spend();
      all.current = [...all.current, ...out.answers.map(({ batch, ids }) => ({ ids, count: batch.items.length, stays: batch.items.filter((x) => x.kept?.length).length, scheduled: batch.items[0]?.state === "SCHEDULED", batchId: batch.batch_id }))];
      setRecorded(all.current);
      setLeft({ ...out, send });
      const f = out.failed && failureOf(out.failed.error);
      // A changed record's refusal names each line by its person; it carries no per-line words or code.
      if (f?.kind === "refused") setRefused(new Map(f.refusals.map((x) => [x.employee_id, f.code === STALE ? { code: STALE, message: "" } : x])));
      if (!out.failed) onAllDone(all.current);
    },
  });
  const go = (send: Send) => {
    if (send.lines.length === 0) return;
    setBusy(true);
    setRefused(new Map());
    run.mutate(send, { onSettled: () => setBusy(false) });
  };
  const failure = left.failed ? failureOf(left.failed.error) : null;
  const now: People = new Map(rows.flatMap((r) => (r.employee ? [[r.employee.id, r.employee] as const] : [])));
  const whatChanged = (id: string) => {
    const [was, is] = [left.send?.shown.get(id), now.get(id)];
    return (was && is && changesOf(was, is).join(", ")) || t("bulk.stale.row");
  };
  return {
    send: (batches: BulkRequest[]) => go({ lines: linesOf(batches), intent: batches[0]?.event_type as Send["intent"], shown: now }),
    /** Checks the set with no answer under its key, then sends the people after it, chunked exactly as before. */
    resume: () => void (left.send && left.failed && go({ ...left.send, lines: [...left.failed.items, ...left.unsent] })),
    busy,
    recorded,
    recordedIds: new Set(recorded.flatMap((r) => r.ids)),
    refused: new Map([...refused].map(([id, x]) => [id, x.code === STALE ? { ...x, message: whatChanged(id) } : x])),
    /** The refusal is for records that changed since they were shown. */
    stale: [...refused.values()].some((x) => x.code === STALE),
    lost: failure?.kind === "lost",
    /** Where a send in several sets stopped: how many went, the set that failed, and who was not sent. */
    left: { done: recorded.reduce((n, r) => n + r.count, 0), failed: left.failed, unsent: left.unsent.length },
    /**
     * What the screen has no per-person answer for (validation, a dissolved unit, an order the server still holds or
     * recorded out of this account's sight): shown with its request id.
     */
    error: busy ? null : failure?.kind === "answered" || (failure?.kind === "lost" && problemOf(left.failed!.error)?.status === 409) ? left.failed!.error : run.error,
  };
}
