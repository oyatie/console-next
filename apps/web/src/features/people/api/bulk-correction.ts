// SPDX-License-Identifier: LicenseRef-Proprietary
// The correction grid: a check of every row, then one write of all of them.
import { api, assertBoundPasskeyHash, unwrap } from "@console/api";
import type { components } from "@console/api/schema";
import { employeeRecord, versionToSend } from "../../../lib/record-versions";

export type BulkCorrection = components["schemas"]["BulkEmployeeCorrectionRequest"];
/** Each row at the version read, past this tab's own writes to other fields (its answer names no versions to keep). */
const pastOwn = (body: BulkCorrection): BulkCorrection => ({
  ...body,
  rows: body.rows?.map((r) => (r.expected_updated_at ? { ...r, expected_updated_at: versionToSend(employeeRecord(r.employee_id), r.expected_updated_at, Object.keys(r.changes)) } : r)),
});
/** Checks every row against the record now and returns what would be written, with a digest to commit by. */
export const previewBulkCorrection = (body: BulkCorrection) => unwrap(api.POST("/api/v1/employees/corrections/bulk/preview", { body: pastOwn(body) }));
/**
 * Writes the previewed rows, all bound to the preview's digest. A sole holder's fields need their passkey over that
 * preview; without it (cancelled, or none registered) the server saves the other cells and names the ones it held.
 */
export async function commitBulkCorrection(body: BulkCorrection, preview: components["schemas"]["BulkEmployeeCorrectionPreview"], key: string) {
  const step_up = preview.step_up_required ? await assertBoundPasskeyHash("EXCEPTION_DECIDE", preview.preview_id, preview.preview_digest).catch(() => undefined) : undefined;
  return unwrap(api.POST("/api/v1/employees/corrections/bulk", { params: { header: { "Idempotency-Key": key } }, body: pastOwn({ ...body, preview_digest: preview.preview_digest, step_up }) }));
}
