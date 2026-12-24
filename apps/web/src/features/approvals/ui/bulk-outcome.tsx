// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { CommandError } from "../../../lib/react/command-error";
import { checkedNote } from "../../../reference/org/found";
import type { BulkApprovalDecisionResult } from "../api";
import { decisionRefusalText } from "../present";
import s from "./approvals-page.module.css";

/**
 * A bulk approval's failure (kept apart from the selection, so an uncertain outcome's check survives clearing it) and
 * what the server decided per item, naming refused items as the list showed them, and approved changes that something
 * keeps from the day they apply.
 */
export function BulkOutcome({ error, receipt }: { error: unknown; receipt: { results: readonly BulkApprovalDecisionResult[]; names: Readonly<Record<string, string>> } | null }) {
  const refused = receipt?.results.filter(r => r.status === "REFUSED") ?? [];
  const name = (id: string) => receipt?.names[id] ?? t("approvals.document.title");
  return (
    <>
      {error ? <CommandError error={error} /> : null}
      {receipt ? (
        <div role="status" className={s.bulkReceipt}>
          <bdi>{t("approvals.bulk.receipt", { decided: receipt.results.length - refused.length, refused: refused.length })}</bdi>
          {refused.map(r => (
            <bdi key={r.id}>{t("approvals.bulk.refusedItem", { name: name(r.id), reason: r.error_code ? decisionRefusalText(r.error_code) : r.message ?? t("approvals.viewer.unavailable") })}</bdi>
          ))}
          {receipt.results.map(r => r.effective_date && r.preflight?.blockers.length ? (
            <bdi key={r.id}>{t("approvals.bulk.refusedItem", { name: name(r.id), reason: checkedNote({}, [t("orgChange.decided.applies", { date: fmtDate(r.effective_date) })], r.preflight).message })}</bdi>
          ) : null)}
        </div>
      ) : null}
    </>
  );
}
