import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { Field, TextInput } from "../../../ui/field/field";
import type { BoardRow } from "../api";
import { GLYPH, markTone } from "../domain/day";
import { draftState, undecided, type Draft } from "../domain/grid";
import { clock } from "../domain/minutes";
import { monthOf } from "../domain/month";
import { closed } from "../domain/month-state";
import { problemText, refusalText, useDeclaredHours } from "../present";
import { DayHours } from "./day-bar";
import { OvertimePress } from "./overtime-press";
import type { useOvertimePress } from "./use-overtime-press";
import s from "./records.module.css";

/**
 * One issue row of the day board (A1-day): the mark, the person (a link to the card), the day bar, the sentence, and
 * one verb. A clock-out or a day not recorded yet is typed in place: the draft waits for the save, which asks for the
 * evidence once for every row. The own row and a closed month's row are read-only, and every row without `onDraft`.
 */
export function DayRow({ row, press, draft, grammarHintId, onDraft, onOpen, onAssign }: { row: BoardRow; press?: ReturnType<typeof useOvertimePress>; draft?: Draft; grammarHintId: string; onDraft?: (value: string | null) => void; onOpen: () => void; onAssign?: () => void }) {
  const declaredHours = useDeclaredHours();
  const mark = row.day.marks[0];
  const tone = mark ? markTone(mark, row.day.entry?.kind === "DECLARED") : undefined;
  const start = row.day.entry?.kind === "CLOCK_IN_ONLY" ? row.day.entry.segments[0]?.start : undefined;
  const typed = draft ? (start !== undefined ? draft.value.slice(draft.value.indexOf("-") + 1) : draft.value) : "";
  const state = draft ? draftState(draft, row.day.plan.kind, declaredHours) : null;
  // Typed in place as soon as it can be known, not only once it is missed.
  const owed = (!row.day.entry || row.day.entry.kind === "VOID") && (row.day.plan.kind === "WORK" || row.day.plan.holiday_work) && !row.day.off_work;
  const inline = onDraft !== undefined && !row.own && !closed(row.month_state) && (start !== undefined || owed);
  const action = row.day.plan.kind === "NO_SCHEDULE" && onAssign ? (
    <Button size="sm" onClick={onAssign}>{t("attendanceRecords.unscheduled.assign")}</Button>
  ) : inline ? (
    <Field label={t(start !== undefined ? "attendanceRecords.board.out" : "attendanceRecords.board.record", { name: row.name })} required={null} error={state && !state.ok ? refusalText(state.code) : undefined}>
      {(p) => (
        <TextInput
          {...p}
          aria-describedby={[grammarHintId, p["aria-describedby"]].filter(Boolean).join(" ")}
          value={typed}
          maxLength={40}
          placeholder={start !== undefined ? "18:00" : "9-18"}
          onChange={(e) => {
            const v = e.target.value.trim();
            onDraft?.(v ? (start !== undefined ? `${clock(start)}-${v}` : v) : null);
          }}
        />
      )}
    </Field>
  ) : (
    <>
      {press && <OvertimePress press={press} days={undecided(row.employee_id, row.day.date, row.day.entry?.id, row.day.recognition.excess_open, row.own || row.own_alone === true || closed(row.month_state))} size="sm" />}
      <Button size="sm" onClick={onOpen}>{t("attendanceRecords.board.open")}</Button>
    </>
  );
  return (
    <div className={s.boardRow} data-day-row="">
      <span aria-hidden>{tone ? GLYPH[tone] : ""}</span>
      <span>
        <Link from="/attendance" to="." search={(x) => ({ ...x, month: monthOf(row.day.date), person: row.employee_id })}>{row.name}</Link> <span className="muted num">{row.employee_number}</span>
        {(row.own || row.own_alone) && <span className="muted"> {t("attendanceRecords.grid.ownTag")}</span>}
      </span>
      <DayHours day={row.day} />
      <span>{mark && <strong>{t(`attendanceRecords.mark.${mark}`)} </strong>}{problemText(row)}{row.own_alone && <bdi><br />{t("attendanceRecords.grid.ownAlone")}</bdi>}{row.day.entry && <bdi data-day-source=""><br /><Chip>{t(`attendanceRecords.source.${row.day.entry.source}`)}</Chip></bdi>}</span>
      <div className={s.rowAction} data-day-action="" role="group" aria-label={t("attendanceRecords.board.nextActionFor", { name: row.name })}>
        {action}
      </div>
    </div>
  );
}
