import type { ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { FileText } from "lucide-react";
import { t } from "@console/i18n";
import { AppliedToast, ReceiptRegion } from "../../../ui/receipt/applied-receipt";
import { receiptAction } from "../../../ui/receipt/receipt-action";
import { foundText, type Found } from "../domain/found";
import { noteChange, useChangeNote } from "./use-change-note";

/**
 * The receipt a change made from the chart or the inbox leaves there (org-19): the user stays where they were working, sees
 * what was recorded, and opens the record from here. It stays until dismissed or replaced; nothing times out.
 * `others` links the open changes the check met.
 */
export function ChangeReceipt({ on, others }: { on?: "inbox"; others?: (found?: Found) => ReactNode }) {
  const n = useChangeNote();
  if (!n || n.on !== on) return null;
  return (
    <ReceiptRegion placement={on && "docked"}>
      <AppliedToast
        warns={n.tone === "warn"}
        message={foundText(n.message, n.found)}
        onDismiss={() => noteChange()}
        actions={<>
          <Link to="/org/changes/$id" params={{ id: n.id }} className={receiptAction} onClick={() => noteChange()}>
            <FileText size={14} aria-hidden />
            {t("orgChange.receipt.open", { code: n.code })}
          </Link>
          {others?.(n.found)}
        </>}
      />
    </ReceiptRegion>
  );
}
