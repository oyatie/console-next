// SPDX-License-Identifier: LicenseRef-Proprietary
// Bulk commands of any size: each sends in requests of up to its server path's cap, one after another, through the
// shared sequential-request helper, and a request with no answer is sent again exactly as it was, under its key.
import { api, ApiError } from "@console/api";
import { hrWaterfallApi } from "@console/api/hr-waterfall";
import type { components, paths } from "@console/api/schema";
import { sendInChunks, type Chunked } from "../../../lib/pure/send-in-chunks";
import {
  bulkAppoint, commitBulkCorrection, commitChangeSet, openChangeSet, previewBulk, previewBulkCorrection, rescindBatch, syncLines, unanswered,
  type BulkCorrection, type BulkRequest, type Intent,
} from "../api";

type LineDraft = paths["/api/v1/change-sets/{id}/lines"]["post"]["requestBody"]["content"]["application/json"];
type Signoffs = components["schemas"]["EmployeeLifecycleSignoffs"];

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
  if (todo.length > 0 && gone.length === todo.length) throw gone[0];
  return run.answers.flat();
}
/** A dated batch rescinded already answers 404; an applied one refuses each person's event as voided. */
export const batchGone = (e: unknown) =>
  e instanceof ApiError && (e.code === "not_found" || (e.refusals.length > 0 && e.refusals.every((r) => r.code === "lifecycle_event_voided")));

/** `MAX_CHANGE_SET_LINES`: the most lines one change set holds, so the most people one commit records. */
const CHANGE_SET_MAX = 500;
/** Per exact chunk and signoffs: its key, and the set its commit went to while that commit has no answer. */
export type CommitKeys = Map<string, { key: string; unanswered?: string }>;

/**
 * A bulk transfer or promotion of any size through the caller's change set, up to the server's cap per set: each chunk
 * is drafted into the open set and committed as one batch (all or nothing), one after another. A commit with no answer
 * is checked by committing that same set again under the same key (an exact replay returns the record if it was
 * applied) before anything is drafted, so the open set is never redrafted over a commit that may have landed.
 */
export const commitInChunks = (lines: readonly LineDraft[], intent: Intent, signoffs: Signoffs, keys: CommitKeys, repin: ReadonlySet<string> = new Set()) =>
  sendInChunks(lines, CHANGE_SET_MAX, async (chunk) => {
    const sig = JSON.stringify([chunk, signoffs]);
    const k = keys.get(sig) ?? { key: crypto.randomUUID() };
    keys.set(sig, k);
    let setId = k.unanswered;
    if (!setId) {
      const set = await openChangeSet(intent);
      await syncLines(set, chunk, repin);
      setId = set.id;
    }
    try {
      const batch = await commitChangeSet(setId, signoffs, k.key);
      delete k.unanswered;
      return { batch, ids: chunk.map((l) => l.employee_id) };
    } catch (e) {
      k.unanswered = unanswered(e) ? setId : undefined;
      throw e;
    }
  });


/** `MAX_BULK_CORRECTION_ROWS`: the most rows one bulk correction, or its check, takes. */
const CORRECTION_MAX = 5_000;
type CorrectionRow = NonNullable<BulkCorrection["rows"]>[number];
type CorrectionPreview = components["schemas"]["BulkEmployeeCorrectionPreview"];

/** The check of every row, in requests of up to the server's cap: one preview per request, in order. Writes nothing. */
export async function previewCorrections(body: BulkCorrection, size = CORRECTION_MAX) {
  const run = await sendInChunks(body.rows ?? [], size, (rows) => previewBulkCorrection({ ...body, rows }));
  if (run.failed) throw run.failed.error;
  return run.answers.length ? run.answers : [await previewBulkCorrection(body)];
}

/** Per exact request: its key, and the request sent while it has no answer (sent again as it was). */
export type CorrectionKeys = Map<string, { key: string; unanswered?: BulkCorrection }>;

/**
 * Writes `body`'s rows in requests of up to the server's cap, one after another: each is checked again and written
 * bound to that check's digest, unless `same` throws because the check moved from the one on screen (then that request
 * is not written, and nothing after it). A write with no answer is sent again exactly as it was, under its key (an
 * exact replay returns its result), before anything else is checked.
 */
export const commitCorrections = (body: BulkCorrection, keys: CorrectionKeys, same: (again: CorrectionPreview, rows: CorrectionRow[]) => void, size = CORRECTION_MAX) =>
  sendInChunks(body.rows ?? [], size, async (rows) => {
    const sig = JSON.stringify({ ...body, rows });
    const k = keys.get(sig) ?? { key: crypto.randomUUID() };
    keys.set(sig, k);
    let sent = k.unanswered;
    if (!sent) {
      const again = await previewBulkCorrection({ ...body, rows });
      same(again, rows);
      sent = { ...body, rows, preview_digest: again.preview_digest };
    }
    try {
      const out = await commitBulkCorrection(sent, k.key);
      delete k.unanswered;
      return out;
    } catch (e) {
      k.unanswered = unanswered(e) ? sent : undefined;
      throw e;
    }
  });

/** `MAX_BULK_EMPLOYEES`: the most people one bulk lifecycle request, or its preview, names. */
const LIFECYCLE_BULK_MAX = 500;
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


/** One outcome of a bulk exit report: the case, or the server's refusal code for that person. */
export type BulkExitRow = { id: string; name: string; ok: boolean; code?: string };

/** `MAX_BULK_EXIT_ITEMS`: the most people one bulk exit request takes. */
const BULK_EXIT_LIMIT = 500;

/**
 * Exit reported for several people with one date and note, in requests of up to the server's cap with a deterministic
 * idempotency key per request, so sending the same people again replays a request whose answer was lost. Returns each
 * person's outcome (refusals stop nobody else), the request that failed and who was not sent.
 */
export async function reportExits(people: { id: string; name: string }[], date: string, note: string, keys: Map<string, string>) {
  const names = new Map(people.map((p) => [p.id, p.name]));
  const run = await sendInChunks(people, BULK_EXIT_LIMIT, (chunk) => {
    const sig = JSON.stringify([date, note, chunk.map((p) => p.id)]);
    const key = keys.get(sig) ?? crypto.randomUUID();
    keys.set(sig, key);
    return hrWaterfallApi(api).bulkReportExitCases({ effective_exit_date: date, site_manager_note: note, items: chunk.map((p) => ({ employee_id: p.id })) }, key);
  });
  const rows: BulkExitRow[] = run.answers.flatMap((res) =>
    res.results.map((item) => ({ id: item.employee_id, name: names.get(item.employee_id) ?? "", ok: item.ok, code: item.ok ? undefined : (item.code || "failed") })),
  );
  return { rows, failed: run.failed, unsent: run.unsent };
}
