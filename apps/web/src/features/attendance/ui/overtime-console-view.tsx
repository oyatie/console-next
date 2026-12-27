// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDateShortWeekday, fmtMinutes } from "@console/i18n/format";
import { ATTENDANCE_MARK, label } from "../../../lib/labels";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { Chip } from "../../../ui/chip";
import { KeyValue, StatRow } from "../../../ui/key-value/key-value";
import { LongTable } from "../../../ui/long-table/long-table";
import { ListRecord } from "../../../ui/patterns/list-record";
import { RecordIdentityBar, RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import { RecordBannerBand } from "../../../ui/patterns/record-banner-band";
import { acknowledgeWeek52, week52Query, type Week52Row } from "../api";
import { clockedText, dateText } from "../present";
import { AttendanceTabNav } from "./attendance-head";
import { useAttendancePhaseLine } from "./use-attendance-phase-line";
import { OvertimeDecisions } from "./overtime-decisions";
import { OvertimeAckBar } from "./overtime-ack-bar";
import { PeriodStepper } from "./period-stepper";
import { useAttendanceBranch } from "./use-attendance-branch";
import { ScopePicker } from "./scope-picker";
import { useShownDate } from "./use-shown-period";
import s from "./attendance-console.module.css";

const route = getRouteApi("/app/attendance");
const TONES = { OK: "ok", WARN: "warn", DANGER: "danger", UNKNOWN: "neutral" } as const;

/** Nothing counted yet is not zero hours. */
const hoursLabel = (row: Week52Row, minutes?: number | null) =>
  !minutes && row.uncounted?.length ? "—" : minutes == null ? t("attendance.overtime.notReported") : fmtMinutes(minutes);

/** The week as counted and planned and, while clock times wait to be counted, with them: the sum its warning stands on. */
const projectedText = (row: Week52Row) =>
  [hoursLabel(row, row.projected_minutes), row.clocked_minutes && t("attendance.overtime.withClocked", { time: fmtMinutes(row.projected_minutes + row.clocked_minutes) })].filter(Boolean).join(" · ");

/** What keeps a day out of the week's hours; clock times alone wait to be counted. */
function DayFault({ day: { mark, in_minutes: from, out_minutes: to } }: { day: NonNullable<Week52Row["uncounted"]>[number] }) {
  const waiting = mark === "NO_RECORD" && (from !== undefined || to !== undefined);
  return <Chip tone="warn">{waiting ? t("me.attendance.desk.state.UNCOUNTED") : label(ATTENDANCE_MARK, mark)}</Chip>;
}

/** Where the week stands, or what keeps it from being counted; the pane names each such day. */
function WeekLine({ row }: { row: Week52Row }) {
  const fault = row.tone === "UNKNOWN" ? row.uncounted?.[0] : undefined;
  if (fault) return <DayFault day={fault} />;
  return <Chip tone={TONES[row.tone]}>{t(`attendance.overtime.${row.tone}`)}</Chip>;
}

export function OvertimeConsoleView() {
  const search = route.useSearch();
  const navigate = route.useNavigate();
  const date = useShownDate(todayKst(), true);
  const scope = useAttendanceBranch(search.wp);
  const board = useQuery({ ...week52Query(date, scope.branch), enabled: scope.enabled });
  const [selectedId, setSelectedId] = useState<string>();
  const go = (patch: Record<string, unknown>) => void navigate({ search: prev => ({ ...prev, ...patch }) });

  const items = scope.enabled ? board.data?.items ?? [] : [];
  const selectedRow = items.find(r => r.employee_id === selectedId);
  const ack = useCommand({
    run: (row: Week52Row) => acknowledgeWeek52(row.employee_id, row.week_start),
    invalidates: ["/api/v1/attendance"],
    awaitFirstRead: true,
    announce: (row) => t("attendance.overtime.ackDone", { name: row.name }),
  });
  const confirmAck = () => {
    if (selectedRow) ack.mutate(selectedRow);
  };
  const counts = {
    OK: items.filter(r => r.tone === "OK").length,
    WARN: items.filter(r => r.tone === "WARN").length,
    DANGER: items.filter(r => r.tone === "DANGER").length,
    UNKNOWN: items.filter(r => r.tone === "UNKNOWN").length,
  };

  const noLimits = items.some(r => r.tone === "UNKNOWN" && !r.uncounted?.length);
  const phaseLine = useAttendancePhaseLine();
  return (
    <ListRecord
      q={scope.read(board)}
      tabs={<AttendanceTabNav tab="overtime" />}
      head={{
        title: t("attendance.title"),
        titleId: "attendance-overtime-title",
        meta: phaseLine,
      }}
      filters={
        <div className={s.filterPair}>
          <PeriodStepper unit="week" variant="boxed" value={date} onChange={nextDate => go({ date: nextDate, month: undefined })} />
          <ScopePicker compact value={scope.picker} onChange={wp => go({ wp, unit: undefined })} />
        </div>
      }
      stats={
        items.length > 0 ? (
          <StatRow
            label={t("attendance.tab.overtime")}
            items={[
              { key: "ok", label: t("attendance.overtime.OK"), value: counts.OK },
              { key: "warn", label: t("attendance.overtime.WARN"), value: counts.WARN, tone: counts.WARN > 0 ? "warn" : undefined },
              { key: "danger", label: t("attendance.overtime.DANGER"), value: counts.DANGER, tone: counts.DANGER > 0 ? "danger" : undefined },
              { key: "unknown", label: t("settingsHub.unknown"), value: counts.UNKNOWN, tone: "muted" },
            ]}
          />
        ) : undefined
      }
      notes={
        noLimits ? (
          <RecordBannerBand tone="warn">
            <bdi>{t("attendance.week.unknown.reason")}</bdi>
          </RecordBannerBand>
        ) : undefined
      }
      list={
        <div className={s.tableWrap}>
          <LongTable<Week52Row>
            label={t("attendance.tab.overtime")}
            rows={items}
            rowId={row => row.employee_id}
            hasMore={false}
            onLoadMore={() => {}}
            density="compact"
            mobileLayout="compact"
            activeRowId={selectedRow?.employee_id}
            onRowAction={id => setSelectedId(id)}
            empty={t(scope.unavailable ? "attendanceRecords.scope.unavailable" : "attendance.overtime.empty")}
            columns={[
              { id: "person", type: "text", header: t("attendance.col.person"), card: "title", rowHeader: true, cell: row => row.name },
              { id: "current", type: "duration", width: 88, header: t("attendance.week.hours"), card: "fact", cell: row => hoursLabel(row, row.current_minutes) },
              { id: "clocked", type: "duration", width: 128, header: t("attendance.overtime.clocked"), cardHeader: t("attendance.overtime.clocked"), card: "fact", cell: row => row.clocked_minutes ? fmtMinutes(row.clocked_minutes) : null },
              { id: "overtime", type: "duration", width: 88, header: t("attendance.overtime.approved"), card: "fact", cell: row => hoursLabel(row, row.overtime_minutes) },
              {
                id: "ack",
                type: "status",
                width: 120,
                header: t("attendance.overtime.ackCol"),
                card: "fact",
                cell: row => (
                  <Chip tone={row.acked ? "ok" : "neutral"}>
                    {t(row.acked ? "attendance.overtime.acked" : "attendance.overtime.unacked")}
                  </Chip>
                ),
              },
              {
                id: "line",
                type: "status",
                width: noLimits ? 224 : 104,
                header: t("attendance.overtime.line"),
                card: "status",
                cell: row => <WeekLine row={row} />,
              },
            ]}
          />
        </div>
      }
      onSelect={id => setSelectedId(id)}
      record={
        selectedRow
          ? {
              id: selectedRow.employee_id,
              label: t("attendance.overtime.pane.title"),
              title: t("attendance.overtime.pane.title"),
              onClose: () => setSelectedId(undefined),
              children: (
                <div className={s.paneBody}>
                  <RecordIdentityBar
                    name={selectedRow.name}
                    badges={<WeekLine row={selectedRow} />}
                  />
                  <RecordPaneSection title={t("attendance.overtime.pane.title")}>
                    <KeyValue
                      density="dense"
                      label={t("attendance.overtime.pane.title")}
                      items={[
                        { key: "current", label: t("attendance.week.hours"), value: hoursLabel(selectedRow, selectedRow.current_minutes) },
                        ...(selectedRow.clocked_minutes ? [{ key: "clocked", label: t("attendance.overtime.clocked"), value: fmtMinutes(selectedRow.clocked_minutes) }] : []),
                        { key: "overtime", label: t("attendance.overtime.approved"), value: hoursLabel(selectedRow, selectedRow.overtime_minutes) },
                        { key: "projected", label: t("me.attendance.week52.projected"), value: projectedText(selectedRow) },
                        ...(selectedRow.uncounted ?? []).map(day => ({
                          key: day.date,
                          label: (
                            <Link to="/attendance" search={{ tab: "day", date: day.date, wp: search.wp, kind: "PERSON", id: selectedRow.employee_id }}>
                              {fmtDateShortWeekday(day.date)}
                            </Link>
                          ),
                          value: <>{clockedText(day) && `${clockedText(day)} `}<DayFault day={day} /></>,
                        })),
                        {
                          key: "ack",
                          label: t("attendance.overtime.ackCol"),
                          value: (
                            <Chip tone={selectedRow.acked ? "ok" : "neutral"}>
                              {t(selectedRow.acked ? "attendance.overtime.acked" : "attendance.overtime.unacked")}
                            </Chip>
                          ),
                        },
                      ]}
                    />
                  </RecordPaneSection>
                  <OvertimeDecisions key={selectedRow.employee_id + date} employee={selectedRow.employee_id} initialDate={date} />
                  <OvertimeAckBar
                    row={selectedRow}
                    date={date}
                    wp={search.wp}
                    pending={ack.isPending}
                    error={ack.error}
                    onAck={confirmAck}
                  />
                </div>
              ),
            }
          : null
      }
      statusSegments={
        scope.enabled && board.data
          ? [
              {
                id: "summary",
                content: t("attendance.overtime.status.summary", {
                  week: dateText(board.data.week_start),
                  count: items.length,
                }),
              },
              ...(selectedRow ? [{ id: "selected", tone: "strong" as const, content: selectedRow.name }] : []),
            ]
          : undefined
      }
    />
  );
}
