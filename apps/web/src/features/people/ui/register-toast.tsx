import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { Receipt } from "../../../ui/receipt/receipt";
import { receiptAction } from "../../../ui/receipt/receipt-action";
import { StatusDock } from "../../../ui/status-dock/status-dock";
import { receipts, useLastRegistration } from "./use-register-receipts";

/**
 * The newest registration as a receipt (spec §1.4 R37: bottom-left): who, and the employee number the server gave; in the setup
 * phase it can be undone (the record is deleted), otherwise it is only dismissed; it opens the record (a person starting later is not
 * on the default roster, so the receipt is the way to them). Earlier registrations whose number was not recorded stay below it as
 * one count, with the way to the people missing a number, until dismissed, so a run of registrations never hides one.
 * `away`: the reader went on from the roster to a task whose commit bar comes where this stands. What is finished gives way
 * with the press and is back, undo and all, with the roster; an undo not answered yet, or refused, stays.
 */
export function RegisterToast({ inline = false, away = false, listed }: { inline?: boolean; away?: boolean; listed?: boolean }) {
  const last = useLastRegistration(listed);
  if (!last || (away && !last.undoing && !last.undoError)) return null;
  const { missed } = last;
  const content = <>
    {/* One receipt stays mounted for the newest, so its live region announces each registration as it changes. */}
    <div key="newest">
      <Receipt
        state="applied"
        message={[last.title, ...last.notes].join(" · ")}
        onUndo={last.undo}
        undoWhy={last.undoWhy}
        undoing={last.undoing}
        onDismiss={last.drop}
        actions={<Link to="/people/$id" params={{ id: last.r.id }} search={{}} className={receiptAction}>{t("register.openRecord")}</Link>}
      />
      <CommandError error={last.undoError} />
    </div>
    {missed > 0 && (
      <Receipt
        state="applied"
        message={t("register.rrn.missedEarlier", { n: missed })}
        onDismiss={receipts.dropMissed}
        actions={<Link to="/people/data-health" className={receiptAction}>{t("dataHealth.title")}</Link>}
      />
    )}
  </>;
  return inline ? content : <StatusDock>{content}</StatusDock>;
}
