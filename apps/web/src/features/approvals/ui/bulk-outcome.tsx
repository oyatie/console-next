// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { Band } from "../../../ui/band/band";
import { WorklistPadded } from "../../../ui/patterns/worklist-parts";
import { approvedNote } from "../../../reference/org/domain/found";
import type { BulkApprovalDecisionResult } from "../api";
import { decisionErrorText, decisionRefusalText } from "../present";
import type { FailedDecision } from "./use-left-failures";
import s from "./approvals-page.module.css";

/** Decisions that failed after the person moved on, each with its request's title, which opens it again. */
export const LeftFailures = ({ failures }: { failures: readonly FailedDecision[] }) => failures.map(({ id, title, error }) => (
  <CommandError key={id} error={error} own={decisionErrorText}>
    <Link from="/approvals" to="/approvals" search={previous => ({ ...previous, sel: id })} resetScroll={false} className="link">{title}</Link>
  </CommandError>
));

/**
 * A bulk approval's failure (kept apart from the selection, so an uncertain outcome's check survives clearing it),
 * what the server decided per item, naming refused items as the list showed them, what the last check found on each
 * approved change, and the ticked documents that changed before the press.
 */
export function BulkOutcome({ error, receipt, changed }: { error: unknown; changed: readonly string[]; receipt: { results: readonly BulkApprovalDecisionResult[]; names: Readonly<Record<string, string>> } | null }) {
  const refused = receipt?.results.filter(r => r.status === "REFUSED") ?? [];
  const name = (id: string) => receipt?.names[id] ?? t("approvals.document.title");
  return (
    <>
      {error ? <CommandError error={error} /> : null}
      {receipt ? (
        <Band role="status">
          <WorklistPadded>
            <strong>{t("approvals.bulk.receipt", { decided: receipt.results.length - refused.length, refused: refused.length })}</strong>
            {refused.map(r => (
              <div key={r.id}>{t("approvals.bulk.refusedItem", { name: name(r.id), reason: r.error_code ? decisionRefusalText(r.error_code) : r.message ?? t("approvals.viewer.unavailable") })}</div>
            ))}
            {receipt.results.map(r => r.effective_date && r.preflight && r.preflight.blockers.length + r.preflight.warnings.length > 0 ? (
              <div key={r.id} className={s.bulkNote}>{t("approvals.bulk.refusedItem", { name: name(r.id), reason: approvedNote({}, "", { status: "APPROVED", effectiveDate: r.effective_date, preflight: r.preflight }).message })}</div>
            ) : null)}
          </WorklistPadded>
        </Band>
      ) : null}
      {changed.length ? (
        <Band role="status">
          <WorklistPadded>
            {changed.map(name => <div key={name}>{t("approvals.bulk.refusedItem", { name, reason: t("approvals.viewer.changed") })}</div>)}
          </WorklistPadded>
        </Band>
      ) : null}
    </>
  );
}
