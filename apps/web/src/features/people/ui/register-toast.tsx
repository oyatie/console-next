import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { Receipt } from "../../../ui/receipt/receipt";
import { receiptAction } from "../../../ui/receipt/receipt-action";
import { employeeWarningText } from "../present";
import { receipts, useReceipts, type Registered } from "./use-register-receipts";
import { useUndoRegister } from "./use-register";
import { StatusDock } from "../../../ui/status-dock/status-dock";

/**
 * The newest registration as a receipt (spec §1.4 R37: bottom-left): who, and the employee number the server gave; in the setup
 * phase it can be undone (the record is deleted), otherwise it is only dismissed; it opens the record (a person starting later is not
 * on the default roster, so the receipt is the way to them). Earlier registrations whose number was not recorded stay below it as
 * one count, with the way to the people missing a number, until dismissed, so a run of registrations never hides one.
 */
export function RegisterToast({ inline = false }: { inline?: boolean }) {
  const [last, ...earlier] = useReceipts();
  if (!last) return null;
  const missed = earlier.filter((r) => r.missedNumber).length;
  const content = <>
    {/* One receipt stays mounted for the newest, so its live region announces each registration as it changes. */}
    <RegisterReceipt key="newest" r={last} />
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

function RegisterReceipt({ r }: { r: Registered }) {
  const undo = useUndoRegister();
  return (
    <div>
      <Receipt
        state="applied"
        message={[t("register.saved", { name: r.name, number: r.number }), ...(r.warnings ?? []).map(employeeWarningText), ...(r.missedNumber ? [r.missedNumber] : [])].join(" · ")}
        onUndo={r.undoable ? () => undo.mutate({ id: r.id, updatedAt: r.updatedAt }, { onSuccess: () => receipts.drop(r.id) }) : undefined}
        undoing={undo.isPending}
        onDismiss={() => receipts.drop(r.id)}
        actions={<Link to="/people/$id" params={{ id: r.id }} search={{}} className={receiptAction}>{t("register.openRecord")}</Link>}
      />
      <CommandError error={undo.error} />
    </div>
  );
}
