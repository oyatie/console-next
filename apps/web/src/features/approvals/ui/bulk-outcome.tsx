// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { Band } from "../../../ui/band/band";
import { WorklistPadded } from "../../../ui/patterns/worklist-parts";
import type { BulkApprovalDecisionResult } from "../api";
import { decisionErrorText, decisionRefusalText } from "../present";
import type { FailedDecision } from "./use-left-failures";

/** Decisions that failed after the person moved on, each with its request's title, which opens it again. */
export const LeftFailures = ({ failures }: { failures: readonly FailedDecision[] }) => failures.map(({ id, title, error }) => (
  <CommandError key={id} error={error} own={decisionErrorText}>
    <Link from="/approvals" to="/approvals" search={previous => ({ ...previous, sel: id })} resetScroll={false} className="link">{title}</Link>
  </CommandError>
));

/**
 * A bulk approval's failure (kept apart from the selection, so an uncertain outcome's check survives clearing it) and
 * what the server decided per item, naming refused items as the list showed them.
 */
export function BulkOutcome({ error, receipt }: { error: unknown; receipt: { results: readonly BulkApprovalDecisionResult[]; names: Readonly<Record<string, string>> } | null }) {
  const refused = receipt?.results.filter(r => r.status === "REFUSED") ?? [];
  return (
    <>
      {error ? <CommandError error={error} /> : null}
      {receipt ? (
        <Band role="status">
          <WorklistPadded>
            <strong>{t("approvals.bulk.receipt", { decided: receipt.results.length - refused.length, refused: refused.length })}</strong>
            {refused.map(r => (
              <div key={r.id}>{t("approvals.bulk.refusedItem", { name: receipt.names[r.id] ?? t("approvals.document.title"), reason: r.error_code ? decisionRefusalText(r.error_code) : r.message ?? t("approvals.viewer.unavailable") })}</div>
            ))}
          </WorklistPadded>
        </Band>
      ) : null}
    </>
  );
}
