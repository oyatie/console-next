// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, type ReactNode } from "react";
import { Check, TriangleAlert, Undo2, X } from "lucide-react";
import { t } from "@console/i18n";
import { StatusDock } from "../status-dock/status-dock";
import { WholeDates } from "../whole-dates";
import s from "./receipt.module.css";

export type Placement = { placement?: "inline" | "docked" };
export type AppliedProps = { message: string; onUndo?: () => void; onDismiss: () => void; undoing?: boolean; undoWhy?: string; warns?: boolean; actions?: ReactNode };

/** The live region a receipt speaks from, in the flow or in the dock at the foot. */
export function ReceiptRegion({ placement, children }: Placement & { children: ReactNode }) {
  const content = <div role="status" className={placement === "docked" ? `${s.region} ${s.docked}` : s.region}>{children}</div>;
  return placement === "docked" ? <StatusDock>{content}</StatusDock> : content;
}

/** The receipt of what is applied already: what was done, its links, undo where the server can put it back. */
export function AppliedToast({ message, onUndo, onDismiss, undoing, undoWhy, warns, actions }: AppliedProps) {
  const saidId = useId();
  return (
    <div className={s.toast}>
      <div className={s.said}>
        {warns ? <TriangleAlert size={16} aria-hidden /> : <Check size={16} aria-hidden />}
        <span id={saidId} className={s.grow}><WholeDates>{[message, undoWhy].filter(Boolean).join(" · ")}</WholeDates></span>
        {onUndo && (
          <button type="button" className={s.undo} onClick={undoWhy ? undefined : onUndo} disabled={undoing} aria-disabled={undoWhy ? true : undefined} aria-describedby={undoWhy && saidId}>
            <Undo2 size={14} aria-hidden />
            {t("uiReceipt.undoApplied")}
          </button>
        )}
        {actions}
      </div>
      <button type="button" className={`${s.undo} ${s.close}`} onClick={onDismiss} aria-label={t("uiReceipt.dismiss")}>
        <X size={14} aria-hidden />
      </button>
    </div>
  );
}
