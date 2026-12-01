// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { Button } from "../../../ui/button/button";
import { addDays, nextMonthFirst } from "../../../ui/date/days";
import { DateField } from "../../../ui/date/date-field";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { LongTable } from "../../../ui/long-table/long-table";
import { Pager } from "../../../ui/pager";
import { ListRecord } from "../../../ui/patterns/list-record";
import { Worklist } from "../../../ui/patterns/worklist";
import { Receipt } from "../../../ui/receipt/receipt";
import { pageSize, schedulesQuery, type Schedule } from "../api";
import { CancelSchedule, RoundForm, ScheduleForm } from "./forms";

type Dates = { start: string; end: string };
const month = (date: string): Dates => ({ start: date.slice(0, 7) + "-01", end: addDays(nextMonthFirst(date), -1) });
const equipmentName = (row: Schedule) => [row.management_no || row.equipment_no, row.model].filter(Boolean).join(" · ") || row.site_name;

function DueFilter({ dates, apply }: { dates: Dates; apply: (dates: Dates) => void }) {
  const [draft, setDraft] = useState(dates);
  const [fromInvalid, invalidFrom] = useState(false);
  const [toInvalid, invalidTo] = useState(false);
  const reversed = !!draft.end && draft.start > draft.end;
  return <>
    <DateField label={t("inspection.from")} required today={todayKst()} value={draft.start}
      onChange={start => setDraft({ ...draft, start })} onInvalid={invalidFrom} />
    <DateField label={t("inspection.to")} required today={todayKst()} value={draft.end}
      onChange={end => setDraft({ ...draft, end })} onInvalid={invalidTo} />
    {reversed && <p role="status">{t("inspection.invalidRange")}</p>}
    <Button disabled={!draft.start || !draft.end || fromInvalid || toInvalid || reversed || (draft.start === dates.start && draft.end === dates.end)} onClick={() => apply(draft)}>{t("inspection.apply")}</Button>
  </>;
}

export function InspectionSchedules() { return <ScheduleRegister own={false} />; }
export function MyInspections() { return <ScheduleRegister own />; }

function ScheduleRegister({ own }: { own: boolean }) {
  const [dates, setDates] = useState(() => month(todayKst()));
  const [offset, setOffset] = useState(0);
  const [selected, select] = useState<string>();
  const [includeCancelled, setIncludeCancelled] = useState(false);
  const [change, setChange] = useState<{ mode: "edit" | "cancel"; row: Schedule; generation: number }>();
  const [notice, setNotice] = useState("");
  const [creating, setCreating] = useState(false);
  const [round, setRound] = useState<Schedule>();
  const [receipt, setReceipt] = useState("");
  const query = useQuery(schedulesQuery(own, dates.start, addDays(dates.end, 1), offset, includeCancelled));
  const rows = query.data?.items ?? [];
  const row = rows.find(s => s.id === selected);
  const title = t(own ? "inspection.mine" : "inspection.title");
  const filter = (next: Dates) => { setDates(next); setOffset(0); select(undefined); setReceipt(""); };
  const live = change && rows.find(r => r.id === change.row.id);
  const changed = !!change && query.isSuccess && (!live || live.status !== "SCHEDULED" || live.updated_at !== change.row.updated_at);
  const recover = async () => {
    if (!change) return;
    const fresh = await query.refetch({ throwOnError: true });
    const current = fresh.data?.items.find(r => r.id === change.row.id);
    if (current?.status === "SCHEDULED") setChange({ ...change, row: current, generation: change.generation + 1 });
    else { setChange(undefined); select(current?.id); setNotice(t("inspection.leftView")); }
  };
  const props = {
    q: query, head: { title, titleId: own ? "inspection-rounds" : "inspection-schedules", actions: !own &&
      <Button variant="primary" onClick={() => setCreating(true)}>{t("inspection.create")}</Button> },
    filters: <><DueFilter key={dates.start + dates.end} dates={dates} apply={filter} />
      <Field label={t("inspection.view")} required={false}>{p => <SelectInput {...p} value={includeCancelled ? "history" : "current"}
        onChange={e => { setIncludeCancelled(e.target.value === "history"); setOffset(0); select(undefined); setNotice(""); setReceipt(""); }}>
        <option value="current">{t("inspection.current")}</option><option value="history">{t("inspection.history")}</option>
      </SelectInput>}</Field></>,
    list: <LongTable label={title} rows={rows} rowId={r => r.id} total={rows.length} hasMore={false} onLoadMore={() => {}}
      activeRowId={selected} onRowAction={select} empty={<EmptyState title={t(own ? "inspection.noAssigned" : "inspection.empty")} reason={null} />}
      columns={[
        { id: "equipment", header: t("inspection.equipment"), rowHeader: true, card: "title", cell: equipmentName },
        { id: "site", header: t("inspection.site"), card: "fact", cell: r => r.site_name },
        { id: "due", header: t("inspection.due"), card: "fact", cell: r => fmtDate(r.due_date) },
        { id: "mechanic", header: t("inspection.mechanic"), card: "fact", cell: r => r.mechanic_display_name ?? t("inspection.unavailable") },
        { id: "status", header: t("inspection.status"), card: "status", cell: r => <><span>{t(`inspection.status.${r.status}`)}</span>
          {r.latest_round?.outcome === "FOLLOW_UP_REQUIRED" && <> · <span>{t("inspection.outcome.FOLLOW_UP_REQUIRED")}</span></>}</> },
      ]} />,
    record: row && { id: row.id, title: equipmentName(row), label: t("inspection.details"), onClose: () => select(undefined),
      children: <><KeyValue items={[
        { key: "due", label: t("inspection.due"), value: fmtDate(row.due_date) },
        { key: "cycle", label: t("inspection.cycle"), value: t(`inspection.cycle.${row.cycle}`) },
        { key: "interval", label: t("inspection.interval"), value: row.interval_days },
        { key: "status", label: t("inspection.status"), value: t(`inspection.status.${row.status}`) },
        ...(row.last_change_reason ? [{ key: "reason", label: t(row.status === "CANCELLED" ? "inspection.cancelReason" : "inspection.changeReason"), value: row.last_change_reason }] : []),
        ...(row.note ? [{ key: "note", label: t("inspection.note"), value: row.note }] : []),
        ...(row.completed_at ? [{ key: "done", label: t("inspection.completed"), value: fmtDateTime(row.completed_at) }] : []),
        ...(row.latest_round ? [
          { key: "outcome", label: t("inspection.outcome"), value: t(`inspection.outcome.${row.latest_round.outcome}`) },
          { key: "findings", label: t("inspection.findings"), value: row.latest_round.findings },
          ...(row.latest_round.note ? [{ key: "roundNote", label: t("inspection.roundNote"), value: row.latest_round.note }] : []),
        ] : []),
      ]} />
        {!own && row.status === "SCHEDULED" && <><Button onClick={() => setChange({ mode: "edit", row, generation: 0 })}>{t("inspection.edit")}</Button>
          <Button onClick={() => setChange({ mode: "cancel", row, generation: 0 })}>{t("inspection.cancel")}</Button></>}
        {own && row.status === "SCHEDULED" && <Button variant="primary" onClick={() => setRound(row)}>{t("inspection.record")}</Button>}</> },
    foot: <>{notice && <p role="status">{notice}</p>}{receipt && <Receipt state="applied" message={receipt} onDismiss={() => setReceipt("")} />}
      {query.data && <Pager offset={offset} limit={pageSize} total={query.data.total} onPage={n => { select(undefined); setOffset(n); }} />}</>,
    overlays: <>{!own && creating && <ScheduleForm onClose={() => setCreating(false)} onSaved={date => {
      setCreating(false); if (date < dates.start || date > dates.end) filter(month(date)); else setOffset(0);
      setReceipt(t("inspection.scheduled", { date: fmtDate(date) }));
    }} />}{!own && change && (change.mode === "edit"
      ? <ScheduleForm key={change.row.id + change.generation} existing={change.row} changed={changed} recover={recover} onClose={() => setChange(undefined)} onSaved={date => {
          if (date < dates.start || date > dates.end) filter(month(date));
          setChange(undefined); setNotice(""); setReceipt(t("inspection.changedReceipt", { equipment: equipmentName(change.row) }));
        }} />
      : <CancelSchedule key={change.row.id + change.generation} row={change.row} changed={changed} recover={recover} onClose={() => setChange(undefined)} onSaved={() => {
          setIncludeCancelled(true); setChange(undefined); setNotice(""); setReceipt(t("inspection.cancelledReceipt", { equipment: equipmentName(change.row) }));
        }} />)}{own && round && <RoundForm row={round} onClose={() => setRound(undefined)} onSaved={() => {
      setReceipt(t("inspection.recorded", { equipment: equipmentName(round) })); setRound(undefined);
    }} />}</>,
  };
  return own ? <Worklist {...props} /> : <ListRecord {...props} />;
}
