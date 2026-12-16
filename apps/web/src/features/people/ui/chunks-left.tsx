// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { outcomeUnknown } from "../../../lib/react/command";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";

/**
 * Where a bulk send that went in several requests stopped: how many went, the request with no answer (checked by sending
 * it again under its key, then the rest) or the refused one, and who was not sent. A send that stopped at its only
 * request shows nothing here: the screen's own refusal or check says it, as before. The screen shows a refusal's
 * reason where it shows its other refusals; without `onResume` the screen's own buttons are the way on. `onUndo`
 * offers to undo what went, where the act can be undone, once no request is left unanswered: an unanswered one may
 * have landed too, and undoing only the rest would leave it standing unseen, so the check comes first.
 */
export function ChunksLeft({ done, failed, unsent, busy, onResume, onUndo }: {
  done: number;
  failed: { items: readonly unknown[]; error: unknown } | null;
  unsent: number;
  busy: boolean;
  onResume?: () => void;
  onUndo?: () => void;
}) {
  if (!failed || (done === 0 && unsent === 0)) return null;
  const lost = outcomeUnknown(failed.error);
  const left = failed.items.length + unsent;
  return (
    <Banner
      tone={lost ? "warn" : "danger"}
      live="assertive"
      title={lost ? t("bulk.chunks.unknown", { done, unknown: failed.items.length, unsent }) : t("bulk.chunks.stopped", { done, left })}
      actions={(onResume || onUndo) && (
        <>
          {onUndo && done > 0 && !lost && <Button variant="ghost" disabled={busy} onClick={onUndo}>{t("bulk.rescind.open", { count: done })}</Button>}
          {onResume && <Button variant="primary" disabled={busy} onClick={onResume}>{t(lost ? "bulk.chunks.resume" : "bulk.chunks.sendRest", { count: left })}</Button>}
        </>
      )}
    />
  );
}
