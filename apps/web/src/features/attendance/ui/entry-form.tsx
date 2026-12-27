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
import { valueOf } from "../domain/entry-value";
import { LONGEST_VALUE, parseDraft } from "../domain/grammar";
import { duration } from "../domain/minutes";
import { clockedText, dateText, entryText, refusalText, useDeclaredHours } from "../present";
import { EMPTY_EVIDENCE, evidenceOf } from "../domain/evidence";
import { ApprovesLine } from "./approves-line";
import { CountedChange } from "./counted-change";
import { usePreview } from "./use-preview";
import { EvidenceField } from "./evidence-field";
import s from "./records.module.css";

/**
 * record of an empty or voided day, or correction (A3-correct) or void (A3-void) of one saved entry, docked where the day
 * sheet was. A record needs no reason and shows the clock times it is to take in. reason and evidence start
 * empty; a correction shows what it changes in the hours counted, and one that lowers them needs its evidence (the server says so too). Both keep the old value in
 * the history; a void is undone by recording the day again (record again).
 */
export function EntryForm({ mode, entry, clock, counted, employeeId, name, date, planKind, variant = "dock", onClose, onDone }: {
  mode: "record" | "correct" | "void";
  /** Absent only from a day being recorded for the first time. */
  entry: Entry | null;
  clock?: Day["clock"];
  /** What the server counts for the day now. */
  counted?: Day["planned_vs_actual"];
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
  // A correction starts from the times and the break the day has, so what is not changed stays.
  const saved = mode === "correct" && entry ? valueOf(entry) : "";
  const [text, setText] = useState(saved);
  const value = text.trim() === saved ? "" : text;
  const [reason, setReason] = useState("");
  const [evidence, setEvidence] = useState(EMPTY_EVIDENCE);
  const syntax = value.trim() ? parseDraft(value, undefined, false, { kind: planKind, hours: declaredHours }) : null;
  const [round, setRound] = useState(0);
  const recording = mode === "record", voiding = mode === "void";
  const input = { employee_id: employeeId, work_date: date, value: value.trim(), base_entry_id: entry?.id, long_span_confirmed: confirmed || undefined };
  const preview = usePreview(!voiding && syntax?.ok ? [input] : null, previewEntries, round);
  const cell = preview.data?.cells[0] ?? preview.stale?.cells[0];
  // Hours typed here are approved in the saver's name where the server allows it: its preview says how much.
  const approves = !voiding ? (cell?.approves_minutes ?? 0) : 0;
  const parsed = value.trim() ? parseDraft(value, cell?.long_span_minutes, confirmed, { kind: planKind, hours: declaredHours }) : null;
  const unconfirmed = cell?.long_span_minutes === undefined ? null : parseDraft(value, cell.long_span_minutes, false, { kind: planKind, hours: declaredHours });
  const needsConfirmation = unconfirmed && !unconfirmed.ok && unconfirmed.code === "span_too_long";
  const before = entry && entryText(entry);
  const ev = evidenceOf(evidence);
  const run = useCommand({
    run: (_: void, key: string) =>
      recording ? saveEntries({ cells: [{ ...input, approves_minutes: approves || undefined }], source: "MANUAL", evidence: ev! }, key)
      : mode === "correct" ? correctEntry(entry!.id, { value: value.trim(), long_span_confirmed: confirmed || undefined, reason: reason.trim(), evidence: ev!, approves_minutes: approves || undefined }, key)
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
  </>;
  const actions = (
    <>
      <Button onClick={onClose}>{t("attendanceRecords.back")}</Button>
      {why ? <DisabledReason reason={why} control={(p) => <Button {...p} variant="primary">{label}</Button>} /> : <Button variant={mode === "void" ? "danger" : "primary"} disabled={run.isPending} onClick={() => run.mutate()}>{label}</Button>}
    </>
  );
  const body = (
    <>
      {recording ? clock && <KeyValue items={[{ key: "clock", label: t("me.attendance.records.title"), value: clockedText(clock) }]} />
        : <p>{t("attendanceRecords.correct.before", { value: before! })}</p>}
      {!voiding && (
        <Field label={t(recording ? "attendanceRecords.day.recorded" : "attendanceRecords.correct.after")} required hint={declaredHours ? `${t("attendanceRecords.grammar.hint")} · ${t("attendanceRecords.grammar.hoursHint")}` : t("attendanceRecords.grammar.hint")} error={parsed && !parsed.ok ? refusalText(parsed.code) : undefined}>
          {(p) => <TextInput {...p} value={text} maxLength={LONGEST_VALUE} onChange={(e) => { setText(e.target.value); setConfirmed(false); }} />}
        </Field>
      )}
      {!voiding && needsConfirmation && <Checks label={t("attendanceRecords.longSpan.title")}
        items={[{ id: "value", label: t("attendanceRecords.longSpan.confirm", { cell: `${name} · ${dateText(date)}`, value, span: duration(unconfirmed.span!), minutes: cell!.long_span_minutes! }) }]}
        value={confirmed ? ["value"] : []} onChange={(v) => setConfirmed(v.includes("value"))} isDisabled={run.isPending} />}
      {mode === "correct" && <CountedChange before={counted} after={preview.data?.cells[0]?.after?.planned_vs_actual} />}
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
