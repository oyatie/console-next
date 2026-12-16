// SPDX-License-Identifier: LicenseRef-Proprietary
import { UserX } from "lucide-react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Composer } from "../../../ui/composer/composer";
import { bulkSetupDelete } from "../api";
import { cancelFailure, cancelReceipt, cancelRefusalText, type BulkCancelRefusal } from "../api/bulk-cancel";

/**
 * Registration cancel for the people picked on the roster, setup only: one dialog with the count and one destructive button,
 * since it destroys personal data and cannot be undone. Each person is cancelled as one by one; the roster's receipt
 * then says how many went and lists everyone refused with the reason.
 */
export function BulkCancelSheet({ picked, onClose, onDone }: {
  picked: ReadonlyMap<string, string>;
  onClose: () => void;
  onDone: (message: string, refused: BulkCancelRefusal[]) => void;
}) {
  const count = picked.size;
  const run = useCommand({
    run: () => bulkSetupDelete([...picked.keys()]).catch((error: unknown) => { throw cancelFailure(error); }),
    invalidates: ["/api/v1/employees", "/api/v1/org-structure", "/api/v1/hr/exit-cases"],
    onSuccess: ({ results }) => {
      const receipt = cancelReceipt(results, picked);
      onDone(receipt.message, receipt.refused);
    },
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
      {null}
    </Composer>
  );
}
