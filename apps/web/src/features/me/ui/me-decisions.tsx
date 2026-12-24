// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { t } from "@console/i18n";
import { fmtDateShortWeekday, fmtMinutes, fmtMonth, fmtTimeKst } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { RecordEvent, RecordEvents } from "../../../ui/patterns/record-days-parts";
import { WorklistPadded } from "../../../ui/patterns/worklist-parts";
import { Table } from "../../../ui/table";
import type { OwnAttendanceRecord, OwnException } from "../api";
import { monthFigures, type OwnMonth, type OwnOvertime } from "../domain/own-month";
import { openClockIns, type OpenShift } from "../domain/week";
import { entryText, planText, spanText } from "../present";
import { ClockKind } from "./clock-kind";

const DECISIONS = "me-attendance-decisions";
const CLOCKS = "me-attendance-clocks";
/** The latest clock records shown before the rest are asked for. */
const LATEST = 6;
/** The newest days waiting shown before the rest are asked for: a few minutes early every day must not bury what follows. */
const NEWEST = 3;
const TONE = { WAITING: "warn", APPROVED: "ok", REJECTED: "danger", NOT_WORK: "danger" } as const;

const None = ({ title }: { title: string }) => <WorklistPadded><EmptyState compact title={title} reason={null} /></WorklistPadded>;

function Decision({ date, what, amount, tone, chip, facts, reason }: {
  date: string;
  what?: string;
  amount?: string;
  tone?: "warn" | "ok" | "danger" | "neutral";
  chip: string;
  facts?: ReactNode;
  reason?: string;
}) {
  return (
    <RecordEvent
      title={[fmtDateShortWeekday(date), what].filter(Boolean).join(" · ")}
      amount={amount}
      chip={<Chip tone={tone}>{chip}</Chip>}
      refused={tone === "danger"}
      reason={reason && t("me.attendance.desk.decisions.reason", { reason })}
    >
      {facts}
    </RecordEvent>
  );
}

/** The month's overtime with its decisions, then corrected records and other findings about my days. */
export function MeDecisions({ data, exceptions, today }: { data: OwnMonth; exceptions: readonly OwnException[]; today: string }) {
  const byDate = new Map(data.days.map(d => [d.date, d]));
  // Overtime a manager settled from the exceptions list may have no overtime row of its own.
  const others = exceptions.filter(e => e.kind !== "UNAPPROVED_OVERTIME" || !data.overtime.some(o => o.date === e.work_date));
  const waiting = data.overtime.filter(o => o.status === "WAITING").toSorted((a, b) => b.date.localeCompare(a.date));
  const earlier = waiting.slice(NEWEST);
  const [all, setAll] = useState(false);
  const rows = (overtime: readonly OwnOvertime[]) => overtime.map((o, i) => {
    const day = byDate.get(o.date);
    return (
      <Decision
        key={`${o.date}-${o.status}-${o.from_minutes ?? "all"}-${i}`}
        date={o.date}
        what={o.from_minutes !== undefined && o.to_minutes !== undefined ? spanText(o.from_minutes, o.to_minutes) : undefined}
        amount={fmtMinutes(o.minutes)}
        tone={TONE[o.status]}
        chip={t(`me.attendance.desk.status.${o.status}`)}
        reason={o.reason}
        facts={o.status === "WAITING" && day ? (
          <KeyValue
            density="dense"
            items={[
              { key: "plan", label: t("me.attendance.desk.month.plan"), value: planText(day) },
              { key: "record", label: t("me.attendance.desk.month.record"), value: day.entry ? entryText(day.entry) : "—" },
            ]}
          />
        ) : undefined}
      />
    );
  });
  const { refused } = monthFigures(data, today);
  const meta = [
    fmtMonth(data.month, "name"),
    waiting.length && t("me.attendance.desk.waitingCount", { count: waiting.length }),
    refused && t("me.attendance.desk.refusedCount", { count: refused }),
    data.corrections.length && t("me.attendance.desk.correctedCount", { count: data.corrections.length }),
  ].filter(Boolean).join(" · ");
  const none = data.overtime.length + data.corrections.length + others.length === 0;
  return (
    <section aria-labelledby={DECISIONS}>
      <PaneHead titleId={DECISIONS} title={t("me.attendance.desk.decisions.title")} meta={meta} />
      {none ? <None title={t("me.attendance.desk.decisions.empty")} /> : (
        <RecordEvents>
          {rows(waiting.slice(0, NEWEST))}
          {earlier.length > 0 && (
            <RecordEvent
              title={t("me.attendance.desk.decisions.more", { count: earlier.length })}
              amount={fmtMinutes(earlier.reduce((sum, o) => sum + o.minutes, 0))}
              chip={<Button size="sm" variant="ghost" aria-expanded={all} onClick={() => setAll(!all)}>{t(all ? "attendance.monthConsole.bottom.collapse" : "register.run.showAll")}</Button>}
            />
          )}
          {all && rows(earlier)}
          {rows(data.overtime.filter(o => o.status === "REJECTED"))}
          {rows(data.overtime.filter(o => o.status === "NOT_WORK"))}
          {data.corrections.map(c => (
            <Decision
              key={`${c.date}-${c.corrected_at}`}
              date={c.date}
              what={c.before && c.after ? t("me.attendance.desk.decisions.change", { before: entryText(c.before), after: entryText(c.after) }) : c.before && entryText(c.before)}
              tone="neutral"
              chip={t(c.after ? "me.attendance.desk.decisions.corrected" : "me.attendance.desk.decisions.removed")}
              reason={c.reason}
            />
          ))}
          {others.map(e => (
            <Decision
              key={e.id}
              date={e.work_date}
              what={t(`attendance.exception.${e.kind}`)}
              tone={e.status === "OPEN" ? "warn" : "ok"}
              chip={t(`attendance.exception.${e.status}`)}
              reason={e.resolution?.reason}
              facts={e.resolution ? undefined : e.detail}
            />
          ))}
          {rows(data.overtime.filter(o => o.status === "APPROVED"))}
        </RecordEvents>
      )}
    </section>
  );
}

/** My latest clock records; the rest of what the read holds is one press away. */
export function MeClocks({ records, shift }: { records: readonly OwnAttendanceRecord[]; shift: OpenShift | undefined }) {
  const [all, setAll] = useState(false);
  const open = openClockIns(records, shift);
  return (
    <section aria-labelledby={CLOCKS}>
      <PaneHead
        titleId={CLOCKS}
        title={t("me.attendance.records.title")}
        actions={!all && records.length > LATEST ? <Button size="sm" variant="ghost" onClick={() => setAll(true)}>{t("me.attendance.desk.clocks.all", { count: records.length })}</Button> : undefined}
      />
      {records.length === 0 ? <None title={t("me.attendance.records.empty")} /> : (
        <Table
          label={t("me.attendance.records.title")}
          mobileLayout="rows"
          rows={all ? [...records] : records.slice(0, LATEST)}
          rowId={r => r.id}
          columns={[
            { header: t("me.attendance.records.col.date"), cell: r => fmtDateShortWeekday(r.work_date) },
            { header: t("me.attendance.records.col.kind"), emphasis: "strong", cell: r => <ClockKind record={r} open={open} /> },
            { header: t("me.attendance.records.col.time"), cell: r => <time dateTime={r.occurred_at}>{fmtTimeKst(r.occurred_at)}</time> },
          ]}
        />
      )}
    </section>
  );
}
