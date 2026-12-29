import { useContext, type ReactNode } from "react";
import { ModalOverlay, Button, Dialog, Heading, Modal } from "react-aria-components";
import { X } from "lucide-react";
import { t } from "@console/i18n";
import { Skeleton } from "../skeleton/skeleton";
import { useLiveHold } from "../../lib/live/hold";
import { useCurrentSheetDraft } from "./sheet-draft";
import { useSheetDismiss } from "./sheet-dismiss";
import { FocusBack } from "./focus-back";
import { SheetReadContext } from "./read-context";
import { LineStripContext } from "../../lib/react/line-strip-context";
import { QueryState } from "../../lib/react/query-state";
import { readGroup } from "../../lib/react/query-view";
import s from "./sheet.module.css";

/**
 * A side sheet for one action on a record (components.html §7, detail-sheet-keeps-context): it opens over the side
 * of the page so the record or list stays in view. React Aria keeps focus inside and returns it to the trigger.
 * Anatomy: head (title, subtitle, close), a scrolling body, and a foot that always states the `consequence` (one
 * sentence built from the values the request sends) above the `actions`. Read notices and `notice` sit in the foot above the consequence for
 * what the server said (a refusal, a lost response). `kicker` names where it applies, above the title. While `pending` it cannot be dismissed, by Esc, an outside
 * click or the close button, and its actions cannot be pressed again. `size="lg"` is for a table (bulk lines).
 */
type Props = {
  open: boolean;
  /** A line above the title saying where the action applies (an icon and a path). */
  kicker?: ReactNode;
  title: string;
  subtitle?: ReactNode;
  onClose: () => void;
  pending?: boolean;
  /** An authoritative dirty state; without it, committed form values are compared with this opening. False once what a sheet that stays open sent is in. */
  dirty?: boolean;
  /** The body is read-only (a lost response is being checked); the foot still acts. */
  locked?: boolean;
  /**
   * The lists the body draws from are still arriving: one loading line stands in for the whole body, so the form draws
   * once, whole. Drawn field by field, a list landing late (a catalog's chips) grew above fields already under the
   * pointer and pushed them down.
   */
  loading?: boolean;
  size?: "md" | "lg";
  consequence: ReactNode;
  notice?: ReactNode;
  actions: ReactNode;
  children: ReactNode;
};

export function Sheet(p: Props) {
  useLiveHold(p.open);
  return p.open ? <OpenSheet {...p} /> : null;
}

function OpenSheet(p: Props) {
  const draft = useCurrentSheetDraft();
  const reads = useContext(SheetReadContext);
  const { ref, dirty, armed, held, requestClose, edits, onBackdrop } = useSheetDismiss<HTMLDivElement>({ ...p, dirty: draft?.dirty ?? p.dirty });
  return (
    // The page's own strip lies behind the sheet, so what is read in here says itself that the line is gone.
    <LineStripContext value={false}><SheetReadContext value={[]}><ModalOverlay className={s.overlay} isOpen onOpenChange={(open) => !open && requestClose()}
      isDismissable={false} isKeyboardDismissDisabled={Boolean(p.pending || (dirty && !armed))}
      onPointerDown={(event) => event.target === event.currentTarget && onBackdrop()}>
      <Modal ref={ref} className={s.sheet} data-size={p.size ?? "md"} data-sheet-layer>
        <FocusBack />
        <Dialog className={s.dialog}>
          <div className={s.head}>
            <div className={s.titles}>
              {p.kicker != null && <span className={s.kicker}>{p.kicker}</span>}
              <Heading slot="title" className={s.title}>{p.title}</Heading>
              {p.subtitle != null && <p className={s.subtitle}>{p.subtitle}</p>}
            </div>
            <button type="button" className="btn btn--ghost" aria-label={t("uiSheet.close")} disabled={p.pending} onClick={requestClose}><X size={16} aria-hidden /></button>
          </div>
          <div className={s.body} inert={p.pending || p.locked || undefined} {...edits}>{p.loading ? <Skeleton bones={["title", "row", "row", "row"]} label={t("common.loading")} /> : p.children}</div>
          {(held || (armed && dirty)) && <div className={s.unsaved} role="status">{t(held ? "composer.held" : "composer.unsaved")}</div>}
          <div className={s.foot}>
            {reads.length > 0 && <QueryState q={readGroup(reads)}>{() => null}</QueryState>}
            {p.notice}
            {draft && (draft.problem || draft.restored) && <div role="status">{t(draft.problem ? "draft.unavailable" : "draft.restored")}{draft.restored && !draft.problem && <Button className="btn btn--ghost" onPress={draft.discard}>{t("draft.discard")}</Button>}</div>}
            <div className={s.consequence}>{p.consequence}</div>
            <div className={s.actions} inert={p.pending || undefined}>{p.actions}</div>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay></SheetReadContext></LineStripContext>
  );
}
