import { useId, type ReactNode } from "react";
import { Check, CheckCircle2, Loader2, SearchCheck, Undo2, X } from "lucide-react";
import { t } from "@console/i18n";
import { StatusDock } from "../status-dock/status-dock";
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
 *   says, after the message, why nothing can be undone now: the button stays in reach and does nothing.
 * Keep one Receipt mounted and change its state: the region is `role="status"` throughout, so each
 * change is announced politely. Nothing here times out.
 * `placement="docked"` (record screens, §5): fixed at the foot beside the rail, out of the flow, so a receipt landing
 * never pushes the record under the pointer.
 */
type Placement = { placement?: "inline" | "docked" };
export type ReceiptProps = Placement & (
  | { state: "draft"; message: string; onUndo: () => void }
  | { state: "sending"; message: string; meta?: ReactNode; actions?: ReactNode }
  | { state: "recorded"; message: string; meta?: ReactNode; actions?: ReactNode }
  | { state: "checking"; message?: string }
  | { state: "applied"; message: string; onUndo?: () => void; onDismiss: () => void; undoing?: boolean; undoWhy?: string; actions?: ReactNode });

export function Receipt(props: ReceiptProps) {
  const content = (
    <div role="status" className={props.placement === "docked" ? `${s.region} ${s.docked}` : s.region}>
      <Body {...props} />
    </div>
  );
  return props.placement === "docked" ? <StatusDock>{content}</StatusDock> : content;
}

function Body(props: ReceiptProps) {
  const whyId = useId();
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
      return (
        <div className={s.toast}>
          <Check size={16} aria-hidden />
          <span className={s.grow}>{props.message}{props.undoWhy && <> · <span id={whyId}>{props.undoWhy}</span></>}</span>
          {props.onUndo && (
            <button type="button" className={s.undo} onClick={props.undoWhy ? undefined : props.onUndo} disabled={props.undoing} aria-disabled={props.undoWhy ? true : undefined} aria-describedby={props.undoWhy && whyId}>
              <Undo2 size={14} aria-hidden />
              {t("uiReceipt.undoApplied")}
            </button>
          )}
          {props.actions}
          <button type="button" className={s.undo} onClick={props.onDismiss} aria-label={t("uiReceipt.dismiss")}>
            <X size={14} aria-hidden />
          </button>
        </div>
      );
    case "checking":
      return (
        <div className={`${s.card} ${s.unknown}`}>
          <p className={s.top}><SearchCheck className={s.icon} size={16} aria-hidden />{props.message ?? t("uiReceipt.checking.title")}</p>
          <p className={metadata.meta}>{t("uiReceipt.checking")}</p>
        </div>
      );
  }
}
