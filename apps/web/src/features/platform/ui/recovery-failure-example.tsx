// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { SupportReference } from "../../../lib/react/support-reference";
import { Button } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import s from "./platform-console.module.css";

const REFERENCE = "00000000-0000-0000-0000-000000000000";
/** As ReadReference draws a failure's reference: the server's shortened beside its time, or an operation id in full. */
const SHAPES = [{ at: "2026-12-31T14:59:00Z" }, { compact: false }];

/**
 * A failed recovery read (a shed answer's reason and wait) in each reference shape, stacked so the taller sets the height,
 * so room held out of sight fits it in whatever face the page drew.
 * shortcut: a longer reason than the shed answer's can still outgrow this room; size from the drawn failure if one does.
 */
export function RecoveryFailureExample() {
  return (
    <div className={s.readHold}>
      {SHAPES.map((shape, index) => (
        <EmptyState
          key={index}
          compact
          title={t("tenants.recoveryFailed")}
          reason={`${t("common.read.failedReason")} ${t("common.failed.retryAfter", { seconds: "30" })}`}
          actions={<Button>{t("common.retry")}</Button>}
          meta={<SupportReference reference={REFERENCE} {...shape} />}
        />
      ))}
    </div>
  );
}
