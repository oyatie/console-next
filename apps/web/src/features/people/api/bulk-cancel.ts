// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError } from "@console/api";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { refusalText } from "../../../reference/crud/present";
import { outcomeUnknown } from "../../../lib/react/command";

type Result = components["schemas"]["BulkSetupDeleteResult"];

/**
 * The most people one `POST /employees/setup-deletes` names. The server takes up to 550 (its MAX_SETUP_DELETES, sized
 * on a release build). The worst request measured: 180 imported people took 14.0 s on a debug build and a contended
 * database, 78 ms a person (imported people cost more to cancel than ones registered singly). A third of the 30 s
 * deadline at that cost is 10 000 / 78 = 128 people, kept at 125.
 */
export const SETUP_DELETES_PER_REQUEST = 125;

/** A cancel sent in several requests: everyone answered, and the people a failed or stopped run left (no error: stopped). */
type CancelRun = { results: Result[]; rest?: { ids: string[]; error: unknown } };

/**
 * Sends the picked people in requests of at most `size`, one after another, reporting how many have been answered, until
 * `stop` is aborted. A failed request stops the run: the first one's failure is the dialog's (nobody was cancelled); a later one's is kept
 * with the people it and the ones after it carried, so the receipt counts what was done and names the rest.
 */
export async function cancelInChunks(ids: readonly string[], send: (ids: string[]) => Promise<{ results: Result[] }>, onProgress: (answered: number) => void, size = SETUP_DELETES_PER_REQUEST, stop?: AbortSignal): Promise<CancelRun> {
  const results: Result[] = [];
  for (let at = 0; at < ids.length; at += size) {
    // Stopped: the request on the wire has finished; nothing more is sent.
    if (at > 0 && stop?.aborted) return { results, rest: { ids: ids.slice(at), error: undefined } };
    try {
      results.push(...(await send(ids.slice(at, at + size))).results);
    } catch (error) {
      if (at === 0) throw error;
      return { results, rest: { ids: ids.slice(at), error } };
    }
    onProgress(Math.min(at + size, ids.length));
  }
  return { results };
}

/** A person a bulk registration cancel left in place, with the server's refusal code (its copy names the way out). */
export type BulkCancelRefusal = { id: string; name: string; code?: string; message?: string };

/** A bulk registration cancel's words for a refusal code: its own copy first, then the shared end-refusal copy. */
export const cancelRefusalText = (code: string | undefined) => {
  const id = `crud.bulkCancel.refusal.${code ?? ""}`;
  return isMessageId(id) ? t(id) : refusalText(code);
};

/** What a stopped run's receipt says of the people it did not reach: not cancelled (and why), or not known. */
function restText(rest: NonNullable<CancelRun["rest"]>) {
  const count = rest.ids.length;
  if (rest.error === undefined) return t("crud.bulkCancel.rest.stopped", { count });
  if (outcomeUnknown(rest.error)) return t("crud.bulkCancel.rest.unknown", { count });
  const code = rest.error instanceof ApiError ? rest.error.code : undefined;
  if (code === "setup_deletes_not_applied") return t("crud.bulkCancel.rest.notApplied", { count });
  return t("crud.bulkCancel.rest.refused", { count, reason: cancelRefusalText(code) ?? (rest.error instanceof Error ? rest.error.message : "") });
}

/**
 * The roster's receipt for a bulk registration cancel: how many went, who stayed with which refusal (named as picked),
 * and, when a run stopped early, what became of the rest.
 */
export function cancelReceipt(results: readonly Result[], picked: ReadonlyMap<string, string>, rest?: CancelRun["rest"]) {
  const refused = results.filter((r) => !r.ok).map((r) => ({ id: r.employee_id, name: picked.get(r.employee_id) ?? "", code: r.code, message: r.message }));
  const done = t("crud.bulkCancel.done", { ok: results.length - refused.length, refused: refused.length });
  return { message: rest ? `${done} · ${restText(rest)}` : done, refused };
}

/**
 * The cancel is one transaction, so the server's own failure or its request timeout (503) leaves nobody cancelled: it
 * reads as refused before any write and the same click sends it again. A dropped connection, or a gateway's bare 5xx
 * without the server's answer, stays uncertain, since the request may have run. shortcut: a timeout that fires just after
 * the commit also reads as not applied; sending again then answers not_found for each person already cancelled, which
 * the receipt names.
 */
export const cancelFailure = (error: unknown) =>
  error instanceof ApiError && error.status >= 500 && error.fromServer
    ? new ApiError(error.status, "setup_deletes_not_applied", error.message, error.reasons, error.operationId, error.fromServer, error.refusals, { ...error })
    : error;
