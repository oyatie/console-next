// SPDX-License-Identifier: LicenseRef-Proprietary
import { UserX } from "lucide-react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Composer } from "../../../ui/composer/composer";
import { cancelRefusalText, submitCancelJob } from "../api/bulk-cancel";

/**
 * Registration cancel for the people picked on the roster, setup only: one dialog with the count and one destructive button,
 * since it destroys personal data and cannot be undone. The button hands everyone to the server as one job and closes;
 * the roster then follows the job and shows its receipt, here or after leaving and coming back.
 */
export function BulkCancelSheet({ count, unseen, body, onClose, onStarted }: {
  count: number;
  /** Who of them is not on the screen. */
  unseen?: string;
  /** The people by id, or the roster's filter bound to `count`. */
  body: components["schemas"]["BulkSetupDeleteRequest"];
  onClose: () => void;
  onStarted: () => void;
}) {
  const run = useCommand({
    run: (_: void, key: string) => submitCancelJob(body, key),
    invalidates: ["/api/v1/employees/bulk-jobs"],
    onSuccess: onStarted,
  });
  return (
    <Composer
      commitId="crud-bulk-cancel"
      kicker={<><UserX size={14} aria-hidden />{t("crud.bulkCancel.kicker", { count })}</>}
      title={t("crud.bulkCancel.title", { count })}
      onClose={onClose}
      pending={run.isPending}
      notice={<CommandError error={run.error} own={cancelRefusalText} />}
      consequence={t("crud.bulkCancel.consequence", { count })}
      action={{ kind: "registration", mode: "cancel", count }}
      tone="danger"
      onSubmit={() => run.mutate(undefined)}
    >
      {unseen}
    </Composer>
  );
}
