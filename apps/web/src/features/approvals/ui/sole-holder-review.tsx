// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { focusSoon } from "../../../lib/react/announce";
import { REVIEW_READS } from "../../../lib/live/topics";
import { useCommand } from "../../../lib/react/command";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { Button } from "../../../ui/button/button";
import { acknowledgeSoleHolderReview } from "../api/review";

/** A second person's review of a decision taken alone (a payroll approval step, a salary account's confirmation, one's own leave); the item stays until one records it. */
export function SoleHolderReview({ id }: { id: string }) {
  const review = useCommand({
    run: () => acknowledgeSoleHolderReview(id),
    invalidates: [...REVIEW_READS, "/api/v1/approvals"],
    onSuccess: () => focusSoon("inbox-title"),
    announce: () => t("periodLocks.review.done"),
  });
  return <div>
    <Button size="sm" disabled={review.isPending} onClick={() => review.mutate(undefined)}>{t("periodLocks.review.acknowledge")}</Button>
    <PasskeyError error={review.error} own={code => code === "step_up_failed" ? t("accounts.code.step_up_failed") : undefined} />
  </div>;
}
