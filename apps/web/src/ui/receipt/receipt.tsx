import type { ReactNode } from "react";
import { CheckCircle2, Loader2, SearchCheck, Undo2 } from "lucide-react";
import { t } from "@console/i18n";
import { AppliedToast, ReceiptRegion, type AppliedProps, type Placement } from "./applied-receipt";
import s from "./receipt.module.css";
import metadata from "./receipt-meta.module.css";

/**
 * What an action did, in the order it happens (components.html §11, post-decision-receipt-and-advance):
 * - `draft`: a local change not sent yet; the only state with undo.
 * - `sending`: sent, no record yet. Nothing shows as done (no optimistic success). Work the server runs on its own
 *   (a bulk job) gives its own `meta` and `actions` (its stop), so the card keeps its shape when it turns `recorded`.
 * - `recorded`: the server's receipt. `actions` holds the audit link, the server's follow-up verbs
 *   (change, withdraw) and any open-next link, which goes here, away from the primary decision button.
 * - `checking`: the response was lost; the caller looks the request up again with the same key.
 * - `applied`: a setup change the server applied at once and can put back (spec D18): it stays until dismissed or
 *   replaced, with undo (the server's undo, not a local one); without `onUndo` once it has been undone. `undoWhy`
 *   says, after the message, why nothing can be undone now: the button stays in reach and does nothing. `warns`:
 *   something in its message still stands in the way.
 * Keep one Receipt mounted and change its state: the region is `role="status"` throughout, so each
 * change is announced politely. Nothing here times out.
 * `placement="docked"` (record screens, §5): fixed at the foot beside the rail, out of the flow, so a receipt landing
 * never pushes the record under the pointer.
 */
export type ReceiptProps = Placement & (
  | { state: "draft"; message: string; onUndo: () => void }
  | { state: "sending"; message: string; meta?: ReactNode; actions?: ReactNode }
  | { state: "recorded"; message: string; meta?: ReactNode; actions?: ReactNode }
  | { state: "checking"; message?: string }
  | { state: "applied" } & AppliedProps);

export function Receipt(props: ReceiptProps) {
  return <ReceiptRegion placement={props.placement}><Body {...props} /></ReceiptRegion>;
}

function Body(props: ReceiptProps) {
  switch (props.state) {
    case "draft":
      return (
        <div className={s.toast}>
          <span className={s.tag}>{t("uiReceipt.draft")}</span>
          <span className={s.grow}>{props.message}</span>
          <button type="button" className={s.undo} onClick={props.onUndo}>
            <Undo2 size={14} aria-hidden />
            {t("uiReceipt.undo")}
          </button>
        </div>
      );
    case "sending":
      return (
        <div className={`${s.card} ${s.pending}`}>
          <p className={s.top}><Loader2 className={s.icon} size={16} aria-hidden />{props.message}</p>
          <p className={metadata.meta}>{props.meta ?? t("uiReceipt.sending")}</p>
          {props.actions != null && <div className={s.actions}>{props.actions}</div>}
        </div>
      );
    case "recorded":
      return (
        <div className={s.card}>
          <p className={s.top}><CheckCircle2 className={s.icon} size={16} aria-hidden />{props.message}</p>
          <p className={metadata.meta}>
            <span className={s.badge}>{t("uiReceipt.recorded")}</span>
            {props.meta}
          </p>
          {props.actions != null && <div className={s.actions}>{props.actions}</div>}
        </div>
      );
    case "applied":
      return <AppliedToast {...props} />;
    case "checking":
      return (
        <div className={`${s.card} ${s.unknown}`}>
          <p className={s.top}><SearchCheck className={s.icon} size={16} aria-hidden />{props.message ?? t("uiReceipt.checking.title")}</p>
          <p className={metadata.meta}>{t("uiReceipt.checking")}</p>
        </div>
      );
  }
}
