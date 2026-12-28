// SPDX-License-Identifier: LicenseRef-Proprietary
import { ATTENDANCE_MONTH_STATE } from "../../../lib/labels";
import { useQuery } from "@tanstack/react-query";
import { getRouteApi, Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { Chip } from "../../../ui/chip";
import { ItemList } from "../../../ui/item-list/item-list";
import { StatRow } from "../../../ui/key-value/key-value";
import { RecordPattern } from "../../../ui/patterns/record";
import { RecordSection } from "../../../ui/record/record-section";
import { personMonthQuery, type Day } from "../api";
import { duration } from "../domain/minutes";
import { pageState, type PageState } from "../domain/month-state";
import { dateText, entryText, monthStateText, monthText, shiftText } from "../present";
import { AttendanceTabNav } from "./attendance-head";
import { DayBar, DayBars } from "./day-bar";
import { MarkChip } from "./mark-chip";
import { useMayLock } from "./use-may-lock";
import s from "./records.module.css";

const route = getRouteApi("/app/attendance");

/**
 * person card (A7-card): one person's month exactly as the close will take it (provisional until closed). Not a tab: it
 * opens from a name and its crumb goes back to the grid or board with the scope, month and selection as they were.
 */
export function PersonCard({ id, month }: { id: string; month?: string }) {
  const m = month ?? todayKst().slice(0, 7);
  const q = useQuery(personMonthQuery(id, m));
  const search = route.useSearch();
  const back = { ...search, person: undefined };
  const p = q.data;
  const work = p ? p.days.filter(d => d.plan.kind === "WORK").length : 0;
  const worked = p ? p.days.filter(d => d.recognition.recognised > 0).length : 0;
  const decisions = p
    ? p.days.reduce((n, d) => n + d.marks.filter(x => x === "UNAPPROVED_EXCESS" || x === "WORK_ON_REST_DAY").length, 0)
    : 0;

  const stripItems = p
    ? [
        { key: "sched", label: t("attendanceRecords.card.scheduledDays"), value: t("attendanceRecords.card.days", { count: work }) },
        { key: "worked", label: t("attendanceRecords.card.workedDays"), value: t("attendanceRecords.card.days", { count: worked }) },
        { key: "rec", label: t("attendanceRecords.total.recognisedLong"), value: duration(p.totals.recognised) },
        { key: "unrec", label: t("attendanceRecords.total.unrecognisedLong"), value: duration(p.totals.unrecognised) },
        { key: "nw", label: t("attendanceRecords.total.notWorked"), value: duration(p.totals.not_worked) },
        { key: "dec", label: t("attendanceRecords.card.decisions"), value: decisions },
      ]
    : [];

  return (
    <RecordPattern
      q={q}
      tabs={<AttendanceTabNav tab={search.tab ?? "month"} />}
      head={{
        title: t("attendance.title"), recordTitle: p && `${p.name} ${p.employee_number ?? ""}`.trim(),
        titleId: "attendance-person-title",
        crumbs: [<Link key="b" to="/attendance" search={back}>{t(`attendance.tab.${search.tab ?? "month"}`)}</Link>],
        meta: p ? (
          p.month_state.state === "OPEN" ? (
            p.provisional ? (
              <Chip tone={ATTENDANCE_MONTH_STATE.tone?.OPEN}>
                {t("attendanceRecords.card.provisional", { month: monthText(m) })}
              </Chip>
            ) : undefined
          ) : (
            <MonthStateChip state={pageState([p.month_state])} month={m} />
          )
        ) : undefined,
      }}
      strip={p ? <StatRow label={t("attendanceRecords.card.strip")} items={stripItems} /> : undefined}
      sections={
        p ? (
          <>
            <RecordSection id="att-person-days" no={1} title={t("attendanceRecords.card.daysTitle")} meta={t("attendanceRecords.card.payNote")}>
              <DayBars days={p.days} labels={p.days.map(d => dateText(d.date))}>
                <ItemList
                  label={t("attendanceRecords.card.daysTitle")}
                  items={p.days.map(d => ({ key: d.date, text: <DayLine day={d} /> }))}
                />
              </DayBars>
            </RecordSection>
            <RecordSection id="att-person-history" no={2} title={t("attendanceRecords.card.historyTitle")}>
              <ItemList
                label={t("attendanceRecords.card.historyTitle")}
                empty={t("attendanceRecords.day.noHistory")}
                items={p.history.map(h => ({
                  key: h.entry.id,
                  text: (
                    <>
                      {dateText(h.date)} ·{" "}
                      {h.entry.kind === "VOID" || h.entry.undone ? (
                        <s>{entryText(h.entry.kind, h.entry.segments, h.entry.declared)}</s>
                      ) : (
                        entryText(h.entry.kind, h.entry.segments, h.entry.declared)
                      )}{" "}
                      · <Chip>{t(`attendanceRecords.source.${h.entry.source}`)}</Chip>
                      {h.entry.reason && <> · {h.entry.reason}</>}
                    </>
                  ),
                  end: <bdi className="muted">{h.entry.created_by_name}</bdi>,
                }))}
              />
            </RecordSection>
          </>
        ) : null
      }
      statusSegments={
        p
          ? [
              {
                id: "person",
                tone: "strong",
                content: t("attendance.personConsole.status", {
                  name: p.name,
                  month: monthText(m),
                  recognised: duration(p.totals.recognised),
                }),
              },
            ]
          : undefined
      }
    />
  );
}

function DayLine({ day }: { day: Day }) {
  const r = day.recognition;
  return (
    <div className={s.boardRow}>
      <span className="num">{day.date.slice(8)}</span>
      <bdi>{day.plan.shift ? shiftText(day.plan.shift) : t(`attendance.dayKind.${day.plan.kind}`)}</bdi>
      <DayBar day={day} />
      <bdi>
        {day.entry
          ? t("attendanceRecords.card.pair", { recorded: entryText(day.entry.kind, day.entry.segments, day.entry.declared), recognised: duration(r.recognised) })
          : t("attendanceRecords.day.none")}
      </bdi>
      <div>
        {day.marks.map(m => (
          <MarkChip key={m} mark={m} declared={day.entry?.kind === "DECLARED"} />
        ))}
      </div>
    </div>
  );
}

/** A closed or reopened month on the card: its state, and the way to the lock behind it (the card itself never edits). */
function MonthStateChip({ state, month }: { state: PageState; month: string }) {
  const { link, unlock } = monthStateText(state, month);
  const mayLock = useMayLock();
  const label =
    state.state === "CLOSED"
      ? t("attendanceRecords.card.closed", { month: monthText(month) })
      : state.relockAt
        ? t("attendanceRecords.card.reopened", { at: fmtDateTime(state.relockAt) })
        : t("attendanceRecords.card.reopenedOpenEnded");
  return (
    <>
      <Chip tone={ATTENDANCE_MONTH_STATE.tone?.[state.state]}>{label}</Chip>
      {mayLock ? <Link to="/people/period-locks" search={unlock ? { unlock } : {}}>{link}</Link> : mayLock === false && state.state === "CLOSED" && t("attendanceClose.askLocks")}
    </>
  );
}
