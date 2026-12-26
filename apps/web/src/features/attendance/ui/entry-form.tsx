import { useState } from "react";
import { t } from "@console/i18n";
import { useLiveHold } from "../../../lib/live/hold";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Checks } from "../../../ui/choice/checks";
import { Button } from "../../../ui/button/button";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { DockSheet } from "../../../ui/dock-sheet/dock-sheet";
import { Field, TextInput } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { MonthGridPaneBody } from "../../../ui/patterns/month-grid-parts";
import { commitLabel } from "../../../ui/composer/actions";
import { KeyValue } from "../../../ui/key-value/key-value";
import { approvalChanged, correctEntry, previewEntries, saveEntries, voidEntry, type Day, type Entry } from "../api";
import { lowersShown, parseDraft } from "../domain/grammar";
import { clockedText, dateText, entryText, refusalText, useDeclaredHours } from "../present";
import { EMPTY_EVIDENCE, evidenceOf } from "../domain/evidence";
import { ApprovesLine } from "./approves-line";
import { LeftOutLine } from "./keep-records";
import { usePreview } from "./use-preview";
import { EvidenceField } from "./evidence-field";
import s from "./records.module.css";

/**
 * record of an empty or voided day, or correction (A3-correct) or void (A3-void) of one saved entry, docked where the day
 * sheet was. A record needs no reason and shows the clock times it is to take in. reason and evidence start
 * empty; a correction that lowers what was recorded needs its evidence (the server says so too). Both keep the old value in
 * the history; a void is undone by recording the day again (record again). `clockedAt` names the clock times shown: the
 * save decides about them too.
 */
export function EntryForm({ mode, entry, clock, clockedAt, employeeId, name, date, planKind, variant = "dock", onClose, onDone }: {
  mode: "record" | "correct" | "void";
  /** Absent only from a day being recorded for the first time. */
  entry: Entry | null;
  clock?: Day["clock"];
  clockedAt?: string;
  employeeId: string;
  name: string;
  date: string;
  planKind: string | undefined;
  variant?: "dock" | "pane";
  onClose: () => void;
  onDone: (message: string) => void;
}) {
  useLiveHold(variant === "pane");
  const [confirmed, setConfirmed] = useState(false);
  const declaredHours = useDeclaredHours();
  const [value, setValue] = useState("");
  const [reason, setReason] = useState("");
  const [evidence, setEvidence] = useState(EMPTY_EVIDENCE);
  const syntax = value.trim() ? parseDraft(value, undefined, false, { kind: planKind, hours: declaredHours }) : null;
  const [round, setRound] = useState(0);
  const recording = mode === "record", voiding = mode === "void";
  const input = { employee_id: employeeId, work_date: date, value: value.trim(), base_entry_id: entry?.id, long_span_confirmed: confirmed || undefined, clocked_at: clockedAt };
  const preview = usePreview(!voiding && syntax?.ok ? [input] : null, previewEntries, round);
  const cell = preview.data?.cells[0] ?? preview.stale?.cells[0];
  // Hours typed here are approved in the saver's name where the server allows it: its preview says how much.
  const approves = !voiding ? (cell?.approves_minutes ?? 0) : 0;
  const parsed = value.trim() ? parseDraft(value, cell?.long_span_minutes, confirmed, { kind: planKind, hours: declaredHours }) : null;
  const unconfirmed = cell?.long_span_minutes === undefined ? null : parseDraft(value, cell.long_span_minutes, false, { kind: planKind, hours: declaredHours });
  const needsConfirmation = unconfirmed && !unconfirmed.ok && unconfirmed.code === "span_too_long";
  const before = entry && entryText(entry.kind, entry.segments, entry.declared, entry.break_minutes);
  const ev = evidenceOf(evidence);
  const lowers = !recording && entry && parsed?.ok && lowersShown(entry, parsed.entry, cell?.after?.entry?.break_minutes);
  const run = useCommand({
    run: (_: void, key: string) =>
      recording ? saveEntries({ cells: [{ ...input, approves_minutes: approves || undefined }], source: "MANUAL", evidence: ev! }, key)
      : mode === "correct" ? correctEntry(entry!.id, { value: value.trim(), long_span_confirmed: confirmed || undefined, reason: reason.trim(), evidence: ev!, approves_minutes: approves || undefined, clocked_at: clockedAt }, key)
      : voidEntry(entry!.id, { reason: reason.trim(), evidence: ev! }, key),
    invalidates: ["/api/v1/attendance"],
    settle: true,
    onSuccess: () => onDone(t(recording ? "attendance.hours.done" : voiding ? "attendanceRecords.void.done" : "attendanceRecords.correct.done", { name, date: dateText(date) })),
  });
  // The save refused the figure shown as out of date: ask the preview again for the one it would approve now.
  const [seen, setSeen] = useState<unknown>(null);
  if (run.error !== seen) {
    setSeen(run.error);
    if (approvalChanged(run.error)) setRound(round + 1);
  }
  const why =
    !voiding && !parsed ? t(recording ? "attendance.hours.needsHours" : "attendanceRecords.correct.needsValue")
    : parsed && !parsed.ok ? (refusalText(parsed.code) ?? t("attendanceRecords.correct.needsValue"))
    : !voiding && preview.error ? t("attendanceRecords.save.previewFailed")
    : !voiding && (preview.pending || !preview.data) ? t("attendanceRecords.save.previewing")
    : !voiding && cell?.status === "REFUSED" ? refusalText(cell.code ?? "")
    : !recording && !reason.trim() ? t("attendanceRecords.correct.needsReason")
    : !ev ? t("attendanceRecords.save.needsEvidence")
    : null;
  const label = recording ? commitLabel({ kind: "attendanceHours", mode: "record" }) : t(voiding ? "attendanceRecords.void.commit" : "attendanceRecords.correct.commit");
  const notice = <CommandError error={preview.error ?? run.error} own={refusalText} />;
  const consequence = <>
    {!recording && <div>{t(voiding ? "attendanceRecords.void.consequence" : "attendanceRecords.correct.consequence")}</div>}
    <ApprovesLine minutes={approves} pending={preview.pending} />
    {!voiding && <LeftOutLine after={cell?.after} pending={preview.pending} />}
  </>;
  const actions = (
    <>
      <Button onClick={onClose}>{t("attendanceRecords.back")}</Button>
      {why ? <DisabledReason reason={why} control={(p) => <Button {...p} variant="primary">{label}</Button>} /> : <Button variant={mode === "void" ? "danger" : "primary"} disabled={run.isPending} onClick={() => run.mutate()}>{label}</Button>}
    </>
  );
  const body = (
    <>
      {clock && <KeyValue items={[{ key: "clock", label: t("me.attendance.records.title"), value: clockedText(clock) }]} />}
      {!recording && <p>{t("attendanceRecords.correct.before", { value: before! })}</p>}
      {!voiding && (
        <Field label={t(recording ? "attendanceRecords.day.recorded" : "attendanceRecords.correct.after")} required hint={declaredHours ? `${t("attendanceRecords.grammar.hint")} · ${t("attendanceRecords.grammar.hoursHint")}` : t("attendanceRecords.grammar.hint")} error={parsed && !parsed.ok ? refusalText(parsed.code) : undefined}>
          {(p) => <TextInput {...p} value={value} maxLength={40} onChange={(e) => { setValue(e.target.value); setConfirmed(false); }} />}
        </Field>
      )}
      {!voiding && needsConfirmation && <Checks label={t("attendanceRecords.longSpan.title")}
        items={[{ id: "value", label: t("attendanceRecords.longSpan.confirm", { cell: `${name} · ${dateText(date)}`, value, minutes: cell!.long_span_minutes! }) }]}
        value={confirmed ? ["value"] : []} onChange={(v) => setConfirmed(v.includes("value"))} isDisabled={run.isPending} />}
      {lowers && <p className="muted">{t("attendanceRecords.correct.lowerNeedsEvidence")}</p>}
      {!recording && <Field label={t("attendanceRecords.correct.reason")} required>
        {(p) => <TextArea {...p} value={reason} maxLength={500} onChange={(e) => setReason(e.target.value)} />}
      </Field>}
      <EvidenceField value={evidence} onChange={setEvidence} disabled={run.isPending} />
    </>
  );
  if (variant === "pane") {
    return (
      <MonthGridPaneBody
        pending={run.isPending}
        footer={
          <>
            {notice}
            <div className="t-xs muted">{consequence}</div>
            <div className={s.dayActions} inert={run.isPending || undefined}>{actions}</div>
          </>
        }
      >
        {body}
      </MonthGridPaneBody>
    );
  }
  return (
    <DockSheet
      open
      kicker={`${name} · ${dateText(date)}`}
      title={recording ? label : t(voiding ? "attendanceRecords.void.title" : "attendanceRecords.correct.title")}
      onClose={onClose}
      pending={run.isPending}
      notice={notice}
      consequence={consequence}
      actions={actions}
    >
      {body}
    </DockSheet>
  );
}
