// SPDX-License-Identifier: LicenseRef-Proprietary
import { Suspense, lazy, useState } from "react";
import { chunk } from "../../../lib/chunk-guard";
import { DateInput } from "../../../ui/date/date-input";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { closedText, refusalText } from "../present";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { closed, pageState } from "../domain/month-state";
import { overtimeCsv } from "../domain/overtime-sources";
import { downloadCsv } from "../../../lib/csv-download";
import { Button } from "../../../ui/button/button-base";
import { Composer } from "../../../ui/composer/composer";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { isDate } from "../../../ui/date/days";
import { overtimeDecisionsQuery, recordOvertimeDecision, refusalCode, type OvertimeDecisionInput } from "../api";
import { MonthStateBanner } from "./month-state-banner";
import { OvertimePress, OvertimeTold } from "./overtime-press";
import { useOvertimePress } from "./use-overtime-press";
import s from "./attendance-console.module.css";

// Needed only after a refusal for an unlinked account: kept out of the page's own chunk.
const LinkMyRecord = lazy(() => chunk(import("../../../reference/person/ui/link-my-record")).then((m) => ({ default: m.LinkMyRecord })));

const actions = ["PRIOR_APPROVED", "PRIOR_REJECTED", "POST_APPROVED", "NOT_WORK", "CANCEL"] as const;
const label = (action: OvertimeDecisionInput["action"]) => t(`attendance.overtime.decision.${action}`);
const clock = (minutes: number) => `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
const minute = (value: string) => {
  const match = /^(\d{1,2}):([0-5]\d)$/.exec(value);
  if (!match) return -1;
  return Number(match[1]) * 60 + Number(match[2]);
};

export function OvertimeDecisionSheet({ employee, initialDate, onClose }: { employee: string; initialDate: string; onClose: () => void }) {
  const [date, setDate] = useState(initialDate);
  const [invalidDate, setInvalidDate] = useState(false);
  const [invalidNotice, setInvalidNotice] = useState(false);
  const [action, setAction] = useState<OvertimeDecisionInput["action"]>("POST_APPROVED");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [reason, setReason] = useState("");
  const [grounds, setGrounds] = useState<"PERSONAL_PRESENCE" | "SHIFT_WAIT_NO_WORK" | "OTHER">("PERSONAL_PRESENCE");
  const [evidence, setEvidence] = useState("");
  const [notice, setNotice] = useState("");
  const [target, setTarget] = useState("");
  const changeDate = (value: string) => { setDate(value); setTarget(""); };
  const decisions = useQuery({ ...overtimeDecisionsQuery(employee, date), enabled: isDate(date) });
  const state = decisions.data?.month_state;
  const active = (decisions.data?.decisions ?? []).filter(row => !row.cancelled && !row.cancels_id);
  const reversal = action === "CANCEL";
  const original = active.find(row => row.id === target);
  const start = reversal ? original?.from_minutes ?? -1 : minute(from);
  const end = reversal ? original?.to_minutes ?? -1 : minute(to);
  const sources = decisions.data?.sources ?? [];
  const entryId = sources[0]?.entry_id;
  // A break nobody typed splits a day into stretches; what is open on it is still one question.
  const open = sources.filter(row => row.settlement_state === "OPEN");
  const whole = entryId !== undefined && open.length > 0 && !closed(state) && sources.every(row => row.settlement_state !== "DISPUTED" && row.settlement_state !== "SCHEDULE_REQUIRED")
    ? [{ employee_id: employee, work_date: date, entry_id: entryId, minutes: open.reduce((sum, row) => sum + row.to_minutes - row.from_minutes, 0) }] : [];
  const press = useOvertimePress();
  const nonWork = action === "NOT_WORK";
  const valid = start >= 0 && end > start && end <= 2880;
  const command = useCommand({
    run: (input: OvertimeDecisionInput, key) => recordOvertimeDecision(employee, input, key),
    invalidates: ["/api/v1/attendance"],
    awaitFirstRead: true,
    announce: () => t("attendance.overtime.decision.recorded"),
    onSuccess: onClose,
  });
  return <Composer open title={t("attendance.overtime.decision.title")}
    secondary={<Button type="button" variant="secondary" size="sm" disabled={!decisions.data?.sources.length}
      onClick={() => {
        if (!decisions.data) return;
        const { headers, rows } = overtimeCsv(decisions.data.sources);
        downloadCsv(`overtime-${employee}-${date}.csv`, headers, rows);
      }}>{t("attendance.overtime.decision.export")}</Button>}
    action={{ kind: "attendanceOvertimeDecision", mode: "record" }} onClose={onClose}
    error={command.error} notice={<>
      {state && <MonthStateBanner state={pageState([state])} month={date.slice(0, 7)} />}
      <CommandError error={command.error} own={refusalText} />
      {refusalCode(command.error) === "overtime_approver_employee_required" && <Suspense fallback={null}><LinkMyRecord onLinked={() => command.reset()} /></Suspense>}
    </>} pending={command.isPending}
    dirty={Boolean(reason || from || to || target || evidence || notice)}
    blocked={closed(state) ? { reason: <span className="sr-only">{closedText(date)}</span> } : invalidDate || !isDate(date) || !decisions.isSuccess || !valid || !reason.trim() || (nonWork && (invalidNotice || !entryId || !evidence.trim() || !isDate(notice) || notice < date)) ? { reason: t("attendance.overtime.decision.required") } : undefined}
    onSubmit={() => command.mutate({
      ...(nonWork && entryId ? { non_work: { entry_id: entryId, reason_code: grounds, evidence_ref: evidence.trim(), written_notice_on: notice } } : {}),
      action, work_date: date, from_minutes: start, to_minutes: end, reason: reason.trim(), cancels_id: reversal ? target : null,
    })}>
    <Field label={t("attendance.overtime.decision.date")} required>{props =>
      <DateInput {...props} label={t("attendance.overtime.decision.date")} value={date} onChange={changeDate} onDraftChange={changeDate} onInvalid={setInvalidDate} />}</Field>
    {isDate(date) && <QueryState q={decisions} layout="list">{({decisions: rows, sources}) => <>
      <OvertimePress press={press} days={whole} />
      <OvertimeTold press={press} />
      {sources.length > 0 && <ul aria-label={t("attendance.overtime.decision.sources")}>{sources.map(row => <li key={row.from_minutes}>
        {clock(row.from_minutes)}–{clock(row.to_minutes)} · {t(`attendance.overtime.decision.state.${row.settlement_state}`)}
        {row.prior_rejection_reason && <> · {row.prior_rejection_reason}</>}
        {(row.settlement_state === "OPEN" || row.settlement_state === "DISPUTED") &&
          <Button type="button" size="sm" variant="secondary" onClick={() => { setAction("POST_APPROVED"); setFrom(clock(row.from_minutes)); setTo(clock(row.to_minutes)); }}>
            {t("attendance.overtime.decision.select")}
          </Button>}
      </li>)}</ul>}
      {rows.length === 0 ? <p>{t("attendance.overtime.decision.empty")}</p> : <ul>{rows.map(row =>
        <li key={row.id}><strong>{label(row.action)}</strong> {clock(row.from_minutes)}–{clock(row.to_minutes)} · {row.recorded_by_name} · {fmtDateTime(row.recorded_at)}
          {row.non_work && <> · {t(`reason.excess_not_work.${row.non_work.reason_code}`)} · {row.non_work.evidence_ref} · {t("attendance.overtime.decision.writtenNotice")} {row.non_work.written_notice_on}</>}
          {row.cancelled && <> ({t("attendance.overtime.decision.cancelled")})</>}{row.reason && <> · {row.reason}</>}
        </li>)}</ul>}
        <Field label={t("attendance.overtime.decision.action")} required>{props =>
          <SelectInput {...props} value={action} onChange={e => setAction(e.target.value as OvertimeDecisionInput["action"])}>
            {actions.map(a => <option key={a} value={a} disabled={a === "CANCEL" && !active.length}>{label(a)}</option>)}
          </SelectInput>}</Field>
        {reversal ? <Field label={t("attendance.overtime.decision.choose")} required>{props =>
          <SelectInput {...props} value={target} onChange={e => setTarget(e.target.value)}>
            <option value="">{t("attendance.overtime.decision.choose")}</option>
            {active.map(row => <option key={row.id} value={row.id}>{clock(row.from_minutes)}–{clock(row.to_minutes)} · {label(row.action)}</option>)}
          </SelectInput>}</Field> : <div className={s.filterPair}>
          <Field label={t("attendance.overtime.decision.from")} required>{props => <TextInput {...props} value={from} placeholder="18:00" onChange={e => setFrom(e.target.value)} />}</Field>
          <Field label={t("attendance.overtime.decision.to")} example={t("attendance.overtime.decision.overnight")} error={from && to && !valid ? t("attendance.overtime.decision.range") : undefined} required>{props => <TextInput {...props} value={to} placeholder="20:00" onChange={e => setTo(e.target.value)} />}</Field>
        </div>}
        {nonWork && <>
          <Field label={t("attendance.overtime.decision.grounds")} required>{props => <SelectInput {...props} value={grounds} onChange={e => setGrounds(e.target.value as typeof grounds)}>
            {(["PERSONAL_PRESENCE", "SHIFT_WAIT_NO_WORK", "OTHER"] as const).map(code => <option key={code} value={code}>{t(`reason.excess_not_work.${code}`)}</option>)}
          </SelectInput>}</Field>
          <Field label={t("attendance.overtime.decision.evidenceRef")} required>{props => <TextInput {...props} value={evidence} maxLength={500} onChange={e => setEvidence(e.target.value)} />}</Field>
          <Field label={t("attendance.overtime.decision.writtenNotice")} required>{props =>
            <DateInput {...props} label={t("attendance.overtime.decision.writtenNotice")} min={date} value={notice} onChange={setNotice} onDraftChange={setNotice} onInvalid={setInvalidNotice} />}</Field>
        </>}
        <Field label={t("attendance.overtime.decision.reason")} required>{props => <TextInput {...props} maxLength={2000} value={reason} onChange={e => setReason(e.target.value)} />}</Field>
    </>}</QueryState>}
  </Composer>;
}
