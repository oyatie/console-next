// SPDX-License-Identifier: LicenseRef-Proprietary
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
