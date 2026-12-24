// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect } from "react";
import { isMessageId, t } from "@console/i18n";
import { useQuery } from "@tanstack/react-query";
import { Undo2 } from "lucide-react";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { ActionBar } from "../../../ui/action-bar/action-bar";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { BATCH_READS, entityUndoQuery, orgUndoQuery, refusalCode, undoEntityBatch, undoOrgBatch } from "../api";
import type { FeedRow } from "../domain/feed";

const refusedText = (error: unknown) => {
  const id = `orgHistory.refused.${refusalCode(error) ?? ""}`;
  return isMessageId(id) ? t(id) : undefined;
};

/** How many people undoing the batch moves, or what has to go first; the line is held while the server rehearses it. */
export function UndoPeople({ source, batchId }: { source: FeedRow["source"]; batchId: string }) {
  const org = useQuery({ ...orgUndoQuery(batchId), enabled: source === "org" });
  const entity = useQuery({ ...entityUndoQuery(batchId), enabled: source === "entity" });
  const q = source === "org" ? org : entity;
  if (q.error) return refusedText(q.error) ?? <CommandError read error={q.error} />;
  return q.data ? t("orgHistory.pane.effect.people", { count: q.data.people }) : "\u00a0";
}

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
  const refused = refusedText(undo.error);
  return <ActionBar
    notice={undo.error == null ? undefined : refused ? <Banner tone="danger" live="assertive">{refused}</Banner> : <CommandError error={undo.error} />}
    actions={batchId && <Button id="undo-batch" variant="danger" disabled={undo.isPending} onClick={() => undo.mutate(batchId, { onError: onRefused })}
      // Enter held on the row's button that led here is not a press of this one.
      onKeyDown={e => { if (e.repeat) e.preventDefault(); }}>
      <Undo2 size={16} aria-hidden />{t("orgHistory.undoLabel", { target })}
    </Button>}
  />;
}
