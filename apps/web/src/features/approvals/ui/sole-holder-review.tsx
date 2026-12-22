// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { acknowledgeSoleHolderReview } from "../api/review";

/** A second person's review of a decision taken alone (a payroll run's approval, a salary account's confirmation); the item stays until one records it. */
export function SoleHolderReview({ documentId }: { documentId: string }) {
  const review = useCommand({
    run: () => acknowledgeSoleHolderReview(documentId),
    invalidates: ["/api/v1/me/action-inbox", "/api/v1/approvals"],
    onSuccess: () => focusSoon("inbox-title"),
    announce: () => t("periodLocks.review.done"),
  });
  return <div>
    <Button size="sm" disabled={review.isPending} onClick={() => review.mutate(undefined)}>{t("periodLocks.review.acknowledge")}</Button>
    <CommandError error={review.error} />
  </div>;
}
