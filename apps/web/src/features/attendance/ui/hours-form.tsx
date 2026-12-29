// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t } from "@console/i18n";
import { useLiveHold } from "../../../lib/live/hold";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { commitLabel } from "../../../ui/composer/actions";
import { KeyValue } from "../../../ui/key-value/key-value";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { DockSheet } from "../../../ui/dock-sheet/dock-sheet";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { MonthGridPaneBody } from "../../../ui/patterns/month-grid-parts";
import { approvalChanged, correctEntry, previewEntries, saveEntries, type DayWithPlannedVsActual, type Entry } from "../api";
import { draftOf, hoursBody, totals, unreadable, type Buckets } from "../domain/buckets";
import { EMPTY_EVIDENCE, evidenceOf } from "../domain/evidence";
import { adjustedText, clockedText, dateText, entryText, refusalText } from "../present";
import { ApprovesLine } from "./approves-line";
import { LeftOutLine } from "./keep-records";
import { EvidenceField } from "./evidence-field";
import { HoursEditor } from "./hours-editor";
import { usePreview } from "./use-preview";
import s from "./records.module.css";

/**
 * A day's hours entered as work lines, docked where the day sheet was: a new record of an empty or voided day (a manual
 * save), or a correction of the day's entry with a reason. Either way the evidence is named, the server's preview
 * classifies the lines before the commit, and the done message names what the server split or added. `clockedAt` names
 * the clock times shown: the save decides about them too.
 */
export function HoursForm({ entry, clock, clockedAt, employeeId, name, date, variant = "dock", onClose, onDone }: {
  entry: Entry | null;
  clock?: DayWithPlannedVsActual["clock"];
  clockedAt?: string;
  employeeId: string;
  name: string;
  date: string;
  variant?: "dock" | "pane";
  onClose: () => void;
  onDone: (message: string) => void;
}) {
  useLiveHold(variant === "pane");
  const correcting = entry !== null && entry.kind !== "VOID";
  const [draft, setDraft] = useState(() => draftOf(entry?.kind === "DECLARED" ? entry.declared : undefined));
  const [reason, setReason] = useState("");
  const [evidence, setEvidence] = useState(EMPTY_EVIDENCE);
  const hours = hoursBody(draft);
  const cellInput = hours ? { employee_id: employeeId, work_date: date, value: "", hours, base_entry_id: entry?.id, clocked_at: clockedAt } : null;
  const [round, setRound] = useState(0);
  const preview = usePreview(cellInput ? [cellInput] : null, previewEntries, round);
  const cell = preview.data?.cells[0] ?? preview.stale?.cells[0];
  // Each answer keeps the split it gave the lines it was asked about, so a pending preview never pairs its totals with newer lines.
  const [answered, setAnswered] = useState<{ to: unknown; classified?: { buckets: Buckets; split: number } }>({ to: undefined });
  if (preview.data && answered.to !== preview.data) {
    const buckets = (preview.data.cells[0]?.after as DayWithPlannedVsActual | undefined)?.planned_vs_actual?.buckets;
    setAnswered({ to: preview.data, classified: buckets && hours ? { buckets, split: totals(buckets).overtime - totals(hours).overtime } : undefined });
  }
  // The save approves typed overtime in the saver's name where the server allows it: its preview says how much.
  const open = cell?.approves_minutes ?? 0;
  const ev = evidenceOf(evidence);
  const run = useCommand({
    run: (_: void, key: string) =>
      correcting
        ? correctEntry(entry.id, { value: "", hours: hours!, reason: reason.trim(), evidence: ev!, approves_minutes: open || undefined, clocked_at: clockedAt }, key)
        : saveEntries({ cells: [{ ...cellInput!, approves_minutes: open || undefined }], source: "MANUAL", evidence: ev! }, key),
    invalidates: ["/api/v1/attendance"],
    settle: true,
    onSuccess: (r) => onDone([t("attendance.hours.done", { name, date: dateText(date) }), ...adjustedText(r.adjusted, (id) => (id === employeeId ? name : undefined))].join(" · ")),
  });
  // The save refused the figure shown as out of date: ask the preview again for the one it would approve now.
  const [seen, setSeen] = useState<unknown>(null);
  if (run.error !== seen) {
    setSeen(run.error);
    if (approvalChanged(run.error)) setRound(round + 1);
  }
  const why =
    !hours ? t(unreadable(draft) ? "attendance.hours.unreadable" : "attendance.hours.needsHours")
    : preview.error ? t("attendanceRecords.save.previewFailed")
    : preview.pending || !preview.data ? t("attendanceRecords.save.previewing")
    : cell?.status === "REFUSED" || cell?.status === "CONFLICT" ? (refusalText(cell.code ?? "") ?? t("attendanceRecords.save.previewFailed"))
    : correcting && !reason.trim() ? t("attendanceRecords.correct.needsReason")
    : !ev ? t("attendanceRecords.save.needsEvidence")
    : null;
  const action = { kind: "attendanceHours", mode: correcting ? "correct" : "record" } as const;
  const label = commitLabel(action);
  const notice = <CommandError error={preview.error ?? run.error} own={refusalText} />;
  const consequence = <>
    <div>{t("attendance.hours.consequence")}</div>
    <ApprovesLine minutes={open} pending={preview.pending} />
    <LeftOutLine after={cell?.after} pending={preview.pending} />
  </>;
  const actions = (
    <>
      <Button onClick={onClose}>{t("composer.dismiss")}</Button>
      {why ? <DisabledReason reason={why} control={(p) => <Button {...p} variant="primary">{label}</Button>} /> : <Button variant="primary" disabled={run.isPending} onClick={() => run.mutate()}>{commitLabel(action)}</Button>}
    </>
  );
  const body = (
    <>
      {clock && <KeyValue items={[{ key: "clock", label: t("me.attendance.records.title"), value: clockedText(clock) }]} />}
      {correcting && <KeyValue items={[{ key: "before", label: t("attendance.hours.before"), value: entryText(entry.kind, entry.segments, entry.declared, entry.break_minutes) }]} />}
      <HoursEditor draft={draft} onChange={setDraft} classified={hours ? answered.classified : undefined} pending={preview.pending} disabled={run.isPending} />
      {correcting && (
        <Field label={t("attendanceRecords.correct.reason")} required>
          {(p) => <TextArea {...p} value={reason} maxLength={500} onChange={(e) => setReason(e.target.value)} />}
        </Field>
      )}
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
    <DockSheet open kicker={`${name} · ${dateText(date)}`} title={t("attendance.hours.title")} onClose={onClose} pending={run.isPending} notice={notice} consequence={consequence} actions={actions}>
      {body}
    </DockSheet>
  );
}
