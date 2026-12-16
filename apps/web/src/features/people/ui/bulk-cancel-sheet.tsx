// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef, useState } from "react";
import { UserX } from "lucide-react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Composer } from "../../../ui/composer/composer";
import { bulkSetupDelete } from "../api";
import { cancelFailure, cancelInChunks, cancelReceipt, cancelRefusalText, SETUP_DELETES_PER_REQUEST, type BulkCancelRefusal } from "../api/bulk-cancel";

/**
 * Registration cancel for the people picked on the roster, setup only: one dialog with the count and one destructive button,
 * since it destroys personal data and cannot be undone. Each person is cancelled as one by one, in as many sequential
 * requests as the count needs; the roster's receipt then says how many went and lists everyone refused with the reason.
 */
export function BulkCancelSheet({ picked, onClose, onDone }: {
  picked: ReadonlyMap<string, string>;
  onClose: () => void;
  onDone: (message: string, refused: BulkCancelRefusal[]) => void;
}) {
  const count = picked.size;
  // Over one request's size the people go in sequential requests; the dialog says how many have been answered.
  const [answered, setAnswered] = useState(0);
  const send = (ids: string[]) => bulkSetupDelete(ids).catch((error: unknown) => { throw cancelFailure(error); });
  // Stopping (its control, or leaving the screen) lets the request on the wire finish and sends nothing more.
  const stop = useRef<AbortController | null>(null);
  const [stopping, setStopping] = useState(false);
  useEffect(() => () => stop.current?.abort(), []);
  const run = useCommand({
    run: () => {
      setAnswered(0);
      setStopping(false);
      stop.current = new AbortController();
      return cancelInChunks([...picked.keys()], send, setAnswered, undefined, stop.current.signal);
    },
    invalidates: ["/api/v1/employees", "/api/v1/org-structure", "/api/v1/hr/exit-cases"],
    onSuccess: ({ results, rest }) => {
      const receipt = cancelReceipt(results, picked, rest);
      onDone(receipt.message, receipt.refused);
    },
  });
  // While several requests run, the consequence line says how many have been answered, and announces it.
  const sending = run.isSending && count > SETUP_DELETES_PER_REQUEST;
  return (
    <Composer
      commitId="crud-bulk-cancel"
      kicker={<><UserX size={14} aria-hidden />{t("crud.bulkCancel.kicker", { count })}</>}
      title={t("crud.bulkCancel.title", { count })}
      onClose={onClose}
      pending={run.isPending}
      notice={sending
        ? <Button variant="secondary" aria-disabled={stopping || undefined} onClick={() => (stop.current?.abort(), setStopping(true))}>{t("crud.bulkCancel.stop")}</Button>
        : <CommandError error={run.error} own={cancelRefusalText} />}
      consequence={sending ? <div role="status">{t("crud.bulkCancel.progress", { done: answered, total: count })}</div> : t("crud.bulkCancel.consequence", { count })}
      action={{ kind: "registration", mode: "cancel", count }}
      tone="danger"
      onSubmit={() => run.mutate(undefined)}
    >
      {null}
    </Composer>
  );
}
