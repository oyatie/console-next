// SPDX-License-Identifier: LicenseRef-Proprietary
import { ApiError } from "@console/api";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { refusalText } from "../../../reference/crud/present";

/** A person a bulk registration cancel left in place, with the server's refusal code (its copy names the way out). */
export type BulkCancelRefusal = { id: string; name: string; code?: string; message?: string };

/** A bulk registration cancel's words for a refusal code: its own copy first, then the shared end-refusal copy. */
export const cancelRefusalText = (code: string | undefined) => {
  const id = `crud.bulkCancel.refusal.${code ?? ""}`;
  return isMessageId(id) ? t(id) : refusalText(code);
};

/** The roster's receipt for a bulk registration cancel: how many went, and who stayed with which refusal, named as picked. */
export function cancelReceipt(results: readonly components["schemas"]["BulkSetupDeleteResult"][], picked: ReadonlyMap<string, string>) {
  const refused = results.filter((r) => !r.ok).map((r) => ({ id: r.employee_id, name: picked.get(r.employee_id) ?? "", code: r.code, message: r.message }));
  return { message: t("crud.bulkCancel.done", { ok: results.length - refused.length, refused: refused.length }), refused };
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
