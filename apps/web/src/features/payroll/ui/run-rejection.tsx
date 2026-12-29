// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { decisionReason, isOwnReason, reasonCodesQuery } from "../../../lib/reason-codes";
import { Chip } from "../../../ui/chip";
import { RegisterBlockerItem, RegisterBlockerRow } from "../../../ui/patterns/register-totals-parts";
import type { PayrollRunDetail } from "../domain/run-register";

/** Who sent the run back, when and why, until it is submitted again. */
export function RunRejection({ rejection }: { rejection: NonNullable<PayrollRunDetail["rejection"]> }) {
  const returned = rejection.decision === "RETURNED";
  const domain = returned ? "approval_return" : "org_change_reject";
  const reasons = useQuery({ ...reasonCodesQuery(domain), enabled: isOwnReason(rejection.reason_code) });
  const entry = reasons.data?.items.find(item => item.code === rejection.reason_code);
  return (
    <RegisterBlockerRow title={returned ? <Chip tone="warn">{t("approvals.status.returned")}</Chip> : <Chip tone="danger">{t("payroll.run.REJECTED")}</Chip>}>
      <RegisterBlockerItem
        badge={null}
        subject={rejection.decided_by_name || undefined}
        note={[rejection.decided_at && fmtDateTime(rejection.decided_at), decisionReason(domain, rejection.reason_code, rejection.comment, entry)].filter(Boolean).join(" · ")}
      />
    </RegisterBlockerRow>
  );
}
