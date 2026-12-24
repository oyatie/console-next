// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import type { BulkApprovalDecisionResult } from "../api";
import { decisionRefusalText } from "../present";
import s from "./approvals-page.module.css";

/**
 * A bulk approval's failure (kept apart from the selection, so an uncertain outcome's check survives clearing it),
 * what the server decided per item, naming refused items as the list showed them, and the ticked documents that
 * changed before the press.
 */
export function BulkOutcome({ error, receipt, changed }: { error: unknown; changed: readonly string[]; receipt: { results: readonly BulkApprovalDecisionResult[]; names: Readonly<Record<string, string>> } | null }) {
  const refused = receipt?.results.filter(r => r.status === "REFUSED") ?? [];
  return (
    <>
      {error ? <CommandError error={error} /> : null}
      {receipt ? (
        <div role="status" className={s.bulkReceipt}>
          <bdi>{t("approvals.bulk.receipt", { decided: receipt.results.length - refused.length, refused: refused.length })}</bdi>
          {refused.map(r => (
            <bdi key={r.id}>{t("approvals.bulk.refusedItem", { name: receipt.names[r.id] ?? t("approvals.document.title"), reason: r.error_code ? decisionRefusalText(r.error_code) : r.message ?? t("approvals.viewer.unavailable") })}</bdi>
          ))}
        </div>
      ) : null}
      {changed.length ? (
        <div role="status" className={s.bulkReceipt}>
          {changed.map(name => <bdi key={name}>{t("approvals.bulk.refusedItem", { name, reason: t("approvals.viewer.changed") })}</bdi>)}
        </div>
      ) : null}
    </>
  );
}
