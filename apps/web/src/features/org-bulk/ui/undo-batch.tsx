// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect } from "react";
import { isMessageId, t } from "@console/i18n";
import { Undo2 } from "lucide-react";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { ActionBar } from "../../../ui/action-bar/action-bar";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { BATCH_READS, refusalCode, undoEntityBatch, undoOrgBatch } from "../api";
import type { FeedRow } from "../domain/feed";

/**
 * The one control that undoes the open batch (R27). A refusal the server names is said in its own words, and stays when the
 * batch read again can no longer go.
 */
export function UndoBatch({ row, target, onRefused }: { row: FeedRow; target: string; onRefused?: () => void }) {
  const undo = useCommand({
    run: async (batchId: string, key: string) => void (row.source === "org" ? await undoOrgBatch(key, batchId) : await undoEntityBatch(key, batchId)),
    invalidates: BATCH_READS,
    announce: () => t("orgHistory.undone"),
    // The button goes with the undo: focus stays with the batch it was about.
    onSuccess: () => focusSoon("history-batch"),
  });
  const batchId = "batchId" in row.undo ? row.undo.batchId : undefined;
  const taken = !batchId && undo.error != null;
  useEffect(() => {
    if (taken && document.activeElement === document.body) focusSoon("history-batch");
  }, [taken]);
  if (!batchId && !taken) return null;
  const code = `orgHistory.refused.${refusalCode(undo.error) ?? ""}`;
  return <ActionBar
    notice={undo.error == null ? undefined : isMessageId(code) ? <Banner tone="danger" live="assertive">{t(code)}</Banner> : <CommandError error={undo.error} />}
    actions={batchId && <Button id="undo-batch" variant="danger" disabled={undo.isPending} onClick={() => undo.mutate(batchId, { onError: onRefused })}
      // Enter held on the row's button that led here is not a press of this one.
      onKeyDown={e => { if (e.repeat) e.preventDefault(); }}>
      <Undo2 size={16} aria-hidden />{t("orgHistory.undoLabel", { target })}
    </Button>}
  />;
}
