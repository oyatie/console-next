// SPDX-License-Identifier: LicenseRef-Proprietary
// Bulk commands of any size: each sends in requests of up to its server path's cap, one after another, through the
// shared sequential-request helper, and a request with no answer is sent again exactly as it was, under its key.
import { ApiError } from "@console/api";
import type { components, paths } from "@console/api/schema";
import { sendInChunks, type Chunked } from "../../../lib/pure/send-in-chunks";
import {
  bulkAppoint, byIdsQuery, commitChangeSet, IDS_PER_READ, openChangeSet, previewBulk, rescindBatch, syncLines, unanswered,
  type BulkRequest, type Intent,
} from "../api";

type LineDraft = paths["/api/v1/change-sets/{id}/lines"]["post"]["requestBody"]["content"]["application/json"];
type Signoffs = components["schemas"]["EmployeeLifecycleSignoffs"];
type Employee = components["schemas"]["Employee"];

/**
 * Rescinds every batch one act was recorded as, one after another, each all or nothing; `confirm` false asks each which
 * reservations it would re-check and writes nothing. `undone` keeps each batch rescinded with how many it put back, so
 * asking again after a refusal part way goes on from the refused one.
 */
export async function rescindBatches(batchIds: readonly string[], body: { reason_code: string; note?: string; confirm: boolean }, undone: Map<string, number>) {
  const todo = batchIds.filter((id) => !undone.has(id));
  const gone: unknown[] = [];
  const run = await sendInChunks(todo, 1, async ([id]) => {
    try {
      const out = await rescindBatch(id!, body);
      if (body.confirm) undone.set(id!, out.filter((o) => o.rescinded).length);
      return out;
    } catch (e) {
      // Undone already (by someone else, or by a rescind whose answer was lost): nothing left there, so go on.
      if (!batchGone(e)) throw e;
      gone.push(e);
      if (body.confirm) undone.set(id!, 0);
      return [];
    }
  });
  if (run.failed) throw run.failed.error;
  // Gone is said only of the whole act: no batch of it rescinded, here or before the dialog last closed.
  if (gone.length > 0 && gone.length === todo.length && batchIds.every((id) => !undone.get(id))) throw gone[0];
  return run.answers.flat();
}
/** A dated batch rescinded already answers 404; an applied one refuses each person's event as voided. */
export const batchGone = (e: unknown) =>
  e instanceof ApiError && (e.code === "not_found" || (e.refusals.length > 0 && e.refusals.every((r) => r.code === "lifecycle_event_voided")));

/**
 * `MAX_CHANGE_SET_LINES`: the most lines one change set holds, so the most people one commit records. A third of the
 * 30 s request deadline at the measured 16.65 ms a line (debug build), rounded down to 50: floor(10,000 / 16.65 / 50) * 50.
 */
export const CHANGE_SET_MAX = 600;
/** Per exact chunk and signoffs: its key, and the set its commit went to, until the server refuses it. */
export type CommitKeys = Map<string, { key: string; sentTo?: string }>;

/**
 * A bulk transfer or promotion of any size through the caller's change set, up to the server's cap per set: each chunk
 * is drafted into the open set and committed as one batch (all or nothing), one after another. The
 * people are read again once drafted, and one who `hasMoved` since the screen showed them refuses the set as the server
 * would, so nothing goes out against a record nobody saw. A commit with no answer is checked by committing that same set again under the same key (an exact replay
 * returns the record if it was applied) before anything is drafted, so the open set is never redrafted over a commit
 * that may have landed; a refused one ends its key, and the same people sent again are a new order.
 */
export const commitInChunks = (lines: readonly LineDraft[], intent: Intent, signoffs: Signoffs, keys: CommitKeys, hasMoved: (id: string, now: Employee | undefined) => boolean) =>
  sendInChunks(lines, CHANGE_SET_MAX, async (chunk) => {
    const sig = JSON.stringify([chunk, signoffs]);
    const k = keys.get(sig) ?? { key: crypto.randomUUID() };
    keys.set(sig, k);
    const ids = chunk.map((l) => l.employee_id);
    const checking = k.sentTo !== undefined;
    if (!k.sentTo) {
      const set = await openChangeSet(intent);
      await syncLines(set, chunk);
      const read = await sendInChunks(ids, IDS_PER_READ, (part) => byIdsQuery(part).queryFn());
      if (read.failed) throw read.failed.error;
      const now = new Map(read.answers.flatMap((r) => r.items).map((e) => [e.id, e]));
      const moved = ids.filter((id) => hasMoved(id, now.get(id)));
      if (moved.length) throw new ApiError(409, "stale_record", "", [], undefined, true, moved.map((employee_id) => ({ employee_id, code: "stale_record", message: "" })));
      k.sentTo = set.id;
    }
    try {
      return { batch: await commitChangeSet(k.sentTo, signoffs, k.key), ids };
    } catch (e) {
      if (unanswered(e)) throw e;
      // Checking, only an answer about the order itself says how it ended: a lapsed sign-in or a busy server says nothing of it.
      if (checking && !(e instanceof ApiError && (e.status === 409 || e.status === 422))) throw new ApiError(0, "command_unknown", "");
      keys.delete(sig);
      throw e;
    }
  });

/**
 * `MAX_BULK_EMPLOYEES`: the most people one bulk lifecycle request, or its preview, names. A third of the 30 s request
 * deadline at the measured 17.60 ms a person (debug build), rounded down to 50: floor(10,000 / 17.60 / 50) * 50.
 */
export const LIFECYCLE_BULK_MAX = 550;
/** Each batch's people, in order, with the batch they belong to (a request holds one batch's act). */
const lifecyclePeople = (batches: readonly BulkRequest[]) => batches.flatMap((b, batch) => (b.employee_ids ?? []).map((id) => ({ batch, id })));
const lifecycleBody = (batches: readonly BulkRequest[], chunk: { batch: number; id: string }[]): BulkRequest => ({ ...batches[chunk[0]!.batch]!, employee_ids: chunk.map((p) => p.id) });

/** Every refusal the server would give `batches`, from previews of up to its cap; writes nothing, so a failure fails it all. */
export async function previewInChunks(batches: readonly BulkRequest[]) {
  const run = await sendInChunks(lifecyclePeople(batches), LIFECYCLE_BULK_MAX, (chunk) => previewBulk(lifecycleBody(batches, chunk)), (p) => p.batch);
  if (run.failed) throw run.failed.error;
  return run.answers.flatMap((c) => c.refusals);
}

/**
 * `batches` (each one act and date) in requests of up to the server's cap, one after another, each all or nothing under
 * a key per exact body: sending the same people again replays a request whose answer was lost, never records it twice.
 */
/**
 * The requests a stopped send left (the one that failed, then the ones not sent), taken from what was sent rather than
 * rebuilt from records the applied requests may have changed: sent again, the failed one keeps its exact body and key.
 */
export const remainingOf = (batches: readonly BulkRequest[], run: Pick<Chunked<{ batch: number; id: string }, unknown>, "failed" | "unsent">) => {
  const left = new Set([...(run.failed?.items ?? []), ...run.unsent].map((p) => p.id));
  return batches.map((b) => ({ ...b, employee_ids: (b.employee_ids ?? []).filter((id) => left.has(id)) })).filter((b) => b.employee_ids.length > 0);
};

export const appointInChunks = (batches: readonly BulkRequest[], keys: Map<string, string>) =>
  sendInChunks(lifecyclePeople(batches), LIFECYCLE_BULK_MAX, (chunk) => {
    const body = lifecycleBody(batches, chunk);
    const sig = JSON.stringify(body);
    if (!keys.has(sig)) keys.set(sig, crypto.randomUUID());
    return bulkAppoint(body, keys.get(sig)!);
  }, (p) => p.batch);
