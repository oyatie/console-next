import { useState, type ReactNode } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate, fmtDayClock } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { lasting, refusalNow, type NextStep } from "../present";
import { CancelDialog } from "./cancel-dialog";
import { ChangeRefused } from "./change-refused";
import { DraftEditor } from "./draft-editor";
import type { Note } from "./use-note";
import css from "./org-change.module.css";

type Detail = components["schemas"]["OrgChangeDetail"];
type Scheduled = Extract<NextStep, { kind: "scheduled" }>;

/**
 * A scheduled change (org-02): it applies by itself at the server-provided instant on its effective date, and until then it can be moved
 * (schedule edit: the date or the reason; moved to today it applies at once) or cancelled (schedule cancel), each with its
 * consequence said first. A due one can be applied now (`effectuate`), unless it was refused: then it says why.
 */
export function ChangeScheduled({ d, s, title, refetch, onNote, effectuate }: {
  d: Detail;
  s: Scheduled;
  title: string;
  refetch: () => Promise<{ data?: Detail }>;
  onNote: (n: Note) => void;
  effectuate: ReactNode;
}) {
  const [editing, setEditing] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const date = d.applies_at ? fmtDayClock(d.applies_at) : fmtDate(d.effectiveDate);
  const refused = refusalNow(d);
  const stuck = refused && lasting(refused);
  return (
    <>
      {refused ? <ChangeRefused d={d} refused={refused} canMove={s.canTouch} refetch={refetch} onMoved={onNote} /> : (
        <>
          <p>{s.days > 0 ? t("orgChange.scheduled.title", { date, days: s.days }) : t("orgChange.scheduled.due", { date })}</p>
          {s.canTouch && s.days <= 0 && effectuate}
        </>
      )}
      {s.canTouch && !editing && (
        <div className={css.bar}>
          {/* Another date or reason does not help a change whose own content cannot apply: cancelling is the way on. */}
          {!stuck && <><Button id="change-reschedule" onClick={() => setEditing(true)}>{t("orgChange.scheduled.edit")}</Button><span className={css.spacer} /></>}
          <Button variant={stuck ? "primary" : "ghost-danger"} id="change-unschedule" onClick={() => setCancelling(true)}>{t("orgChange.scheduled.cancel")}</Button>
        </div>
      )}
      {editing && <DraftEditor d={d} scheduled refetch={refetch} onSaved={() => undefined} onNote={onNote} onClose={() => setEditing(false)} />}
      <CancelDialog d={d} title={title} scheduled open={cancelling} onClose={() => setCancelling(false)} refetch={refetch} onNote={onNote} />
    </>
  );
}
