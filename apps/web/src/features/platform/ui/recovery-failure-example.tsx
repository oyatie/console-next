// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import meta from "../../../ui/receipt/receipt-meta.module.css";

/** As long as a server operation id, which a failed read shows in full. */
const REFERENCE = "00000000-0000-0000-0000-000000000000";

/**
 * A failed recovery read as it usually draws (a shed answer's reason and wait, a full reference), so room held out of
 * sight fits it in whatever face the page drew.
 * shortcut: a longer reason than the shed answer's can still outgrow this room; size from the drawn failure if one does.
 */
export function RecoveryFailureExample() {
  return (
    <EmptyState
      compact
      title={t("tenants.recoveryFailed")}
      reason={`${t("common.read.failedReason")} ${t("common.failed.retryAfter", { seconds: "30" })}`}
      actions={<Button>{t("common.retry")}</Button>}
      meta={
        <div className={meta.meta}>
          <span>{t("common.supportReference")} <code>{REFERENCE}</code></span>
          <Button variant="ghost" size="sm">{t("common.supportReference.copy")}</Button>
        </div>
      }
    />
  );
}
