// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { SEARCH_DEBOUNCE_MS } from "../../../lib/freshness";
import { todayKst } from "../../../lib/pure/today";
import { readsAreStale, useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Composer } from "../../../ui/composer/composer";
import { DateField } from "../../../ui/date/date-field";
import { Field, TextInput } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { TextArea } from "../../../ui/field/text-area";
import { NumberField } from "../../../ui/number-field/number-field";
import { Pager } from "../../../ui/pager";
import { ServerPicker } from "../../../ui/server-picker/server-picker";
import { cancelSchedule, mySchedulesPath, optionsQuery, recordRound, reviseSchedule, scheduleInspection, schedulesPath, type Option, type Schedule, type RoundInput, type ScheduleInput } from "../api";

const invalidates = [schedulesPath, mySchedulesPath] as const;
const cycles = ["DAILY", "WEEKLY", "MONTHLY", "QUARTERLY", "YEARLY", "CUSTOM"] as const;

function OptionPicker({ kind, branch, chosen, choose, busy }: {
  kind: "equipment" | "mechanic"; branch?: string; chosen: Option | null; choose: (option: Option | null) => void; busy: boolean;
}) {
  const [text, setText] = useState(chosen?.label ?? "");
  const [search, setSearch] = useState("");
  const [offset, setOffset] = useState(0);
  useEffect(() => {
    const timer = setTimeout(() => setSearch(text.trim()), SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [text]);
  const enabled = kind === "equipment" || !!branch;
  const query = useQuery({ ...optionsQuery(kind, branch, search, offset), enabled });
  const rows = search === text.trim() ? query.data?.items ?? [] : [];
  const options = chosen && !rows.some(r => r.id === chosen.id) ? [chosen, ...rows] : rows;
  const label = t(`inspection.${kind}`);
  return <><ServerPicker label={label} group={label} isRequired readOnly={busy}
    disabledReason={!enabled ? t("inspection.pickEquipmentFirst") : undefined}
    query={text} onQueryChange={value => { setText(value); setOffset(0); }}
    loading={query.isFetching || search !== text.trim()} readError={query.isError ? <CommandError read error={query.error} /> : undefined}
    empty={t("inspection.noOptions")} value={chosen?.id ?? null}
    options={options.map(o => ({ id: o.id, name: o.label }))}
    onChange={id => choose(options.find(o => o.id === id) ?? null)} />
    {enabled && !chosen && !busy && <Pager offset={offset} limit={25} more={query.data?.next_offset != null} onPage={next => setOffset(next > offset ? query.data?.next_offset ?? offset : next)} />}
  </>;
}

type ChangeProps = { existing?: Schedule; changed?: boolean; recover?: () => Promise<void> };
function ReloadSchedule({ recover }: { recover: () => Promise<void> }) {
  const [error, setError] = useState<unknown>();
  const [busy, setBusy] = useState(false);
  return <><p role="status">{t("inspection.stale")}</p><CommandError read error={error} />
    <Button disabled={busy} onClick={async () => {
      setBusy(true); setError(undefined);
      try { await recover(); } catch (failure) { setError(failure); } finally { setBusy(false); }
    }}>{t("inspection.reload")}</Button></>;
}

export function ScheduleForm({ existing, changed, recover, onClose, onSaved }: ChangeProps & { onClose: () => void; onSaved: (date: string) => void }) {
  const [equipment, chooseEquipment] = useState<Option | null>(existing ? { id: existing.equipment_id, branch_id: existing.branch_id, label: [existing.management_no || existing.equipment_no, existing.model, existing.site_name].filter(Boolean).join(" · ") } : null);
  const [mechanic, chooseMechanic] = useState<Option | null>(existing ? { id: existing.mechanic_id, branch_id: existing.branch_id, label: existing.mechanic_display_name ?? t("inspection.unavailable") } : null);
  const [cycle, setCycle] = useState<ScheduleInput["cycle"]>(existing?.cycle ?? "MONTHLY");
  const [days, setDays] = useState(existing ? String(existing.interval_days) : "");
  const [date, setDate] = useState(() => existing?.due_date ?? todayKst());
  const [invalidDate, setInvalidDate] = useState(false);
  const [note, setNote] = useState(existing?.note ?? "");
  const [reason, setReason] = useState("");
  const save = useCommand({ run: ({ input, reason }: { input: ScheduleInput; reason: string }, key) => existing
    ? reviseSchedule(existing.id, { expected_updated_at: existing.updated_at, mechanic_id: input.mechanic_id, cycle: input.cycle, interval_days: input.interval_days, due_date: input.due_date, note: input.note, reason }, key)
    : scheduleInspection(input, key), invalidates, settle: true, onSuccess: (_, sent) => onSaved(sent.input.due_date) });
  const interval = Number(days);
  const edited = existing ? mechanic?.id !== existing.mechanic_id || cycle !== existing.cycle || date !== existing.due_date || interval !== existing.interval_days || note.trim() !== (existing.note ?? "").trim() : !!equipment || !!days || !!note || cycle !== "MONTHLY" || date !== todayKst();
  const stale = !!existing && (changed || (!save.isChecking && readsAreStale(save.error)));
  const ready = equipment && mechanic && equipment.branch_id === mechanic.branch_id && Number.isSafeInteger(interval) && interval > 0 && interval <= 2147483647 && !!date && !invalidDate && !stale && (!existing || (edited && reason.trim()));
  const disabled = save.isPending || !!stale;
  return <Composer open title={t(existing ? "inspection.edit" : "inspection.create")} action={{ kind: "inspectionSchedule", mode: existing ? "change" : "schedule" }}
    dirty={!!edited || !!reason} incomplete={!ready} pending={save.isPending && !save.isChecking} locked={save.isPending}
    error={save.error} notice={stale && recover ? <ReloadSchedule recover={recover} /> : <CommandError error={save.error} />} onClose={onClose}
    onSubmit={() => { if (!ready || !equipment || !mechanic) return false; save.mutate({ input: { branch_id: equipment.branch_id, equipment_id: equipment.id, mechanic_id: mechanic.id, due_date: date, interval_days: interval, cycle, note: note.trim() || null }, reason: reason.trim() }); }}>
    {existing ? <p>{equipment?.label}</p> : <OptionPicker kind="equipment" chosen={equipment} busy={disabled} choose={next => {
      if (next?.branch_id !== equipment?.branch_id) chooseMechanic(null);
      chooseEquipment(next);
    }} />}
    <OptionPicker key={equipment?.branch_id ?? ""} kind="mechanic" branch={equipment?.branch_id} chosen={mechanic} choose={chooseMechanic} busy={disabled} />
    {existing && <Field label={t("inspection.changeReason")} required>{p => <TextArea {...p} maxLength={1000} disabled={disabled} value={reason} onChange={e => setReason(e.target.value)} />}</Field>}
    <Field label={t("inspection.cycle")} required>{p => <SelectInput {...p} value={cycle} disabled={disabled}
      onChange={e => { const value = cycles.find(c => c === e.target.value); if (value) setCycle(value); }}>
      {cycles.map(c => <option key={c} value={c}>{t(`inspection.cycle.${c}`)}</option>)}</SelectInput>}</Field>
    <Field label={t("inspection.interval")} required>{p => <NumberField {...p} variant="integer" min={1} max={2147483647} step={1} disabled={disabled} value={days} onChange={setDays} />}</Field>
    <DateField label={t("inspection.due")} today={todayKst()} required disabled={disabled} value={date} onChange={setDate} onInvalid={setInvalidDate} />
    <Field label={t("inspection.note")} required={false}>{p => <TextArea {...p} disabled={disabled} value={note} onChange={e => setNote(e.target.value)} />}</Field>
  </Composer>;
}

export function RoundForm({ row, onClose, onSaved }: { row: Schedule; onClose: () => void; onSaved: () => void }) {
  const [outcome, setOutcome] = useState<RoundInput["outcome"]>();
  const [findings, setFindings] = useState("");
  const [note, setNote] = useState("");
  const [time, setTime] = useState("");
  const instant = time ? new Date(time + "+09:00") : undefined;
  const ready = outcome && !!findings.trim() && (!instant || Number.isFinite(instant.valueOf()));
  const save = useCommand({ run: (body: RoundInput, key) => recordRound(row.id, body, key), invalidates, settle: true, onSuccess: onSaved });
  return <Composer open title={t("inspection.record")} subtitle={[row.management_no || row.equipment_no, row.model, row.site_name].filter(Boolean).join(" · ")}
    action={{ kind: "inspectionRound", mode: "record" }} dirty={!!outcome || !!findings || !!note || !!time} incomplete={!ready}
    pending={save.isPending && !save.isChecking} locked={save.isPending} error={save.error} notice={<CommandError error={save.error} />}
    onClose={onClose} onSubmit={() => { if (!ready || !outcome) return false; save.mutate({ outcome, findings: findings.trim(), note: note.trim() || null, completed_at: instant?.toISOString() ?? null }); }}>
    <Field label={t("inspection.outcome")} required>{p => <SelectInput {...p} value={outcome ?? ""} disabled={save.isPending}
      onChange={e => setOutcome(e.target.value === "COMPLETED" || e.target.value === "FOLLOW_UP_REQUIRED" ? e.target.value : undefined)}>
      <option value="">{t("inspection.chooseOutcome")}</option>
      {(["COMPLETED", "FOLLOW_UP_REQUIRED"] as const).map(v => <option key={v} value={v}>{t(`inspection.outcome.${v}`)}</option>)}</SelectInput>}</Field>
    <Field label={t("inspection.findings")} required>{p => <TextArea {...p} disabled={save.isPending} value={findings} onChange={e => setFindings(e.target.value)} />}</Field>
    <Field label={t("inspection.completedAtKst")} required={false}>{p => <TextInput {...p} type="datetime-local" disabled={save.isPending} value={time} onChange={e => setTime(e.target.value)} />}</Field>
    <Field label={t("inspection.note")} required={false}>{p => <TextArea {...p} disabled={save.isPending} value={note} onChange={e => setNote(e.target.value)} />}</Field>
  </Composer>;
}

export function CancelSchedule({ row, changed, recover, onClose, onSaved }: {
  row: Schedule; changed: boolean; recover: () => Promise<void>; onClose: () => void; onSaved: () => void;
}) {
  const [reason, setReason] = useState("");
  const save = useCommand({ run: (reason: string, key) => cancelSchedule(row.id, { expected_updated_at: row.updated_at, reason }, key), invalidates, settle: true, onSuccess: onSaved });
  const stale = changed || (!save.isChecking && readsAreStale(save.error));
  return <Composer open title={t("inspection.cancel")} subtitle={[row.management_no || row.equipment_no, row.model, row.site_name].filter(Boolean).join(" · ")}
    action={{ kind: "inspectionSchedule", mode: "cancel" }} dirty={!!reason} incomplete={!reason.trim() || stale}
    pending={save.isPending && !save.isChecking} locked={save.isPending} error={save.error} notice={stale ? <ReloadSchedule recover={recover} /> : <CommandError error={save.error} />}
    onClose={onClose} onSubmit={() => { if (!reason.trim() || stale) return false; save.mutate(reason.trim()); }}>
    <Field label={t("inspection.cancelReason")} required>{p => <TextArea {...p} maxLength={1000} disabled={save.isPending || stale} value={reason} onChange={e => setReason(e.target.value)} />}</Field>
  </Composer>;
}
