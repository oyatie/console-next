import { EmptyState } from "../../../ui/empty-state";
import { Banner } from "../../../ui/banner/banner";
import { useMemo } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Plus } from "lucide-react";
import { t } from "@console/i18n";
import { QueryState } from "../../../lib/react/query-state";
import { readGroup } from "../../../lib/react/query-view";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { ItemList } from "../../../ui/item-list/item-list";
import { SectionHead } from "../../../ui/card/section-head";
import { MonthGrid, type DayTone } from "../../../ui/month-grid/month-grid";
import { calendarQuery, failedWith, layersQuery, type Calendar, type Layer, type ScheduleDay, type ScheduleTree, type ScopeKind } from "../api";
import { monthOf, monthWeeks, shiftMonth } from "../domain/month";
import type { TreeNode } from "../domain/tree";
import { clockText, dateText, monthText, shiftText, spanText, weekdayText } from "../present";
import type { AssignTarget } from "./assign-sheet";
import type { AttendanceSearch } from "./attendance-page";
import { LayerHistory } from "./layer-history";
import { LayerStack } from "./layer-stack";
import { PeriodStepper } from "./period-stepper";
import { ScopeTree } from "./scope-tree";
import { useShownMonth } from "./use-shown-period";
import { inField, useKeys } from "./use-keys";
import s from "./attendance.module.css";

const HOLIDAY = new Set(["PUBLIC_HOLIDAY", "SUBSTITUTE_HOLIDAY", "ELECTION_DAY", "LABOR_DAY", "CONTRACTUAL_HOLIDAY"]);
/** A public holiday is one too where no schedule says whether anybody rests. */
const isHoliday = (d: ScheduleDay) => HOLIDAY.has(d.kind) || (d.kind === "NO_SCHEDULE" && d.holiday_name !== undefined);
const tone = (d?: ScheduleDay): DayTone | undefined => (!d ? undefined : isHoliday(d) ? "holiday" : d.kind === "WEEKLY_HOLIDAY" || d.kind === "REST_DAY" ? "rest" : undefined);

/** The month's most common shift, named once over the calendar. */
function usual(days: readonly ScheduleDay[]): string | undefined {
  const n = new Map<string, number>();
  for (const d of days) if (d.kind === "WORK" && d.shift) n.set(shiftText(d.shift), (n.get(shiftText(d.shift)) ?? 0) + 1);
  return [...n].sort((a, b) => b[1] - a[1])[0]?.[0];
}

/** How many start at each time, for two or three of them; more would not fit a day. */
function starts(shifts: ScheduleDay["shifts"] = []): string[] {
  const n = new Map<number, number>();
  for (const { start, people } of shifts) n.set(start, (n.get(start) ?? 0) + people);
  return n.size === 2 || n.size === 3 ? [...n].map(([start, people]) => `${clockText(start)} ${people}`) : [];
}

function DayCell({ d }: { d?: ScheduleDay }) {
  if (!d) return null;
  // Beside a count of people, hours stand only where every one of them works those.
  const counted = d.working !== undefined;
  const hours = counted ? (d.shifts?.length === 1 ? d.shifts[0] : undefined) : d.holiday_work || d.kind === "WORK" ? d.shift : undefined;
  const own = !counted || (hours && hours.start === d.shift?.start && hours.end === d.shift.end);
  const lines = [
    hours && spanText(hours),
    own && d.holiday_work && t("attendancePatterns.day.holidayWork"),
    // Nobody at work is news on any day but a day off.
    d.working !== undefined && (d.working > 0 || !tone(d)) && t("attendanceSchedule.calendar.working", { count: d.working }),
    ...starts(d.shifts),
  ].filter(Boolean);
  return (
    <span className={s.dayCell}>
      {d.holiday_name && <strong>{d.holiday_name}</strong>}
      {d.kind !== "WORK" && !(d.kind === "NO_SCHEDULE" && counted) && <span>{t(`attendance.dayKind.${d.kind}`)}</span>}
      {own && d.slot_code && <Chip>{d.slot_code}</Chip>}
      {lines.map(line => <span key={String(line)} className="num">{line}</span>)}
    </span>
  );
}

/**
 * A2 calendar: the scope tree, the scope's month (each day: the scheduled that decides it, holidays from the bundled reference
 * data and company holiday), and the layer stack with the one primary, "Assign a schedule to this scope". `[` `]` step the month
 * while focus is in the calendar (never in a text field).
 */
export function CalendarView({ tree, search, onScope, onMonth, onAssign, onCancel, onAddPattern, consoleMode = false }: {
  tree: ScheduleTree;
  search: AttendanceSearch;
  onScope: (kind: ScopeKind, id: string) => void;
  onMonth: (month: string) => void;
  onAssign: (targets: AssignTarget[]) => void;
  onCancel: (l: Layer) => void;
  onAddPattern: () => void;
  consoleMode?: boolean;
}) {
  const fallback = tree.nodes.find((n) => n.kind === "WORKPLACE") ?? tree.nodes[0];
  const scope = search.kind && search.id ? { kind: search.kind, id: search.id } : fallback && { kind: fallback.kind, id: fallback.id };
  const month = useShownMonth();
  const weeks = useMemo(() => monthWeeks(month), [month]);
  const cal = useQuery({ ...calendarQuery(scope?.kind ?? "WORKPLACE", scope?.id ?? "", month), placeholderData: keepPreviousData, enabled: !!scope });
  const history = useQuery({ ...layersQuery(scope?.kind ?? "WORKPLACE", scope?.id ?? ""), placeholderData: keepPreviousData, enabled: !!scope });
  const waitForHistory = history.isPending && !history.isFetched;
  const calendarRead = readGroup([cal, {
    ...history,
    isPending: waitForHistory,
    data: waitForHistory ? undefined : true,
    // History faults stay inline; refusals still remove the shared read region.
    error: failedWith(history.error, 403) || failedWith(history.error, 404) ? history.error : null,
  }]);
  const keys = useKeys<HTMLDivElement>((e) => {
    if (inField(e) || (e.key !== "[" && e.key !== "]")) return false;
    onMonth(shiftMonth(month, e.key === "[" ? -1 : 1));
    return true;
  });
  const scopes = <ScopeTree tree={tree} selected={scope?.id} onSelect={(n: TreeNode) => onScope(n.kind, n.id)} onPerson={(id) => onScope("PERSON", id)} />;
  // Nobody of that id works here in the month: the teams and the months stay, to go on from.
  if (scope?.kind === "PERSON" && failedWith(cal.error, 404)) return (
    <div ref={keys} className={s.calendarLayout}>
      {scopes}
      <div className={s.centerCol}>
        <div className={s.toolbar}><PeriodStepper unit="month" variant={consoleMode ? "boxed" : undefined} value={month} onChange={onMonth} /></div>
        <EmptyState title={t("attendanceSchedule.calendar.notEmployed")} reason={monthText(month)} actions={fallback && <Button onClick={() => onScope(fallback.kind, fallback.id)}>{t("attendanceSchedule.calendar.toScope", { scope: fallback.name })}</Button>} />
      </div>
    </div>
  );
  if (!scope) return <EmptyState title={t("attendanceSchedule.calendar.empty")} reason={t("attendanceSchedule.calendar.empty.reason")} actions={<Button variant="primary" onClick={onAddPattern}>{t("attendancePatterns.types.add")}</Button>} />;
  return (
    // History sets the shared grid row's height; settle both reads before exposing the action below it.
    <QueryState q={calendarRead} layout="grid">{() => {
      const c = cal.data!;
      // While the picked scope's month loads, the calendar still holds the last scope's: assign to what was picked.
      const name = c.scope_id === scope.id ? c.scope_name : tree.nodes.find((n) => n.id === scope.id)?.name;
      const assignButton = (
        <Button variant="primary" size={consoleMode ? "sm" : undefined} disabled={name === undefined} onClick={() => name !== undefined && onAssign([{ kind: scope.kind, id: scope.id, name }])}>
          <Plus size={16} aria-hidden /> {t("attendanceSchedule.assign.open")}
        </Button>
      );
      return <div ref={keys} className={s.calendarLayout}>
      {scopes}
      <div className={s.centerCol}>
        {consoleMode ? (
          // The board keeps the assign command in the period row, so the history below can grow without moving it.
          <div className={s.toolbar}>
            <PeriodStepper unit="month" variant="boxed" value={month} onChange={onMonth} />
            <span className={s.grow} />
            {assignButton}
          </div>
        ) : (
          <PeriodStepper unit="month" value={month} onChange={onMonth} />
        )}
        <Month c={c} month={month} weeks={weeks} />
        <QueryState q={history} inline>{(h) => <LayerHistory consoleMode={consoleMode} layers={h.items} disabled={history.isPlaceholderData || cal.isPlaceholderData} onCancel={onCancel} />}</QueryState>
      </div>
      <aside className={s.sideCol} aria-label={t("attendanceSchedule.side.label")}>
        <LayerStack calendar={c} />
        {consoleMode ? null : <div>{assignButton}</div>}
        <MonthHolidays c={c} />
      </aside>
    </div>;
    }}</QueryState>
  );
}

function Month({ c, month, weeks }: { c: Calendar; month: string; weeks: string[][] }) {
  const byDate = new Map(c.days.map((d) => [d.date, d]));
  const common = usual(c.days);
  const winner = c.stack.find((e) => e.wins);
  const person = c.scope_kind === "PERSON";
  const nobody = !common && c.days.every((d) => d.working === undefined);
  return (
    <>
      {/* The tree marks every other scope that is open. The levels are told for one day, so where none decides it, only a
          month without any shift, and in which nobody has a schedule of their own, has none. */}
      {(person || winner?.layer || nobody) && <p className={s.scopeLine}>
        {person && <strong>{c.scope_name} </strong>}
        {winner?.layer
          ? t("attendanceSchedule.calendar.scopeLine", { scope: c.scope_name, pattern: winner.layer.pattern_name, shift: common ?? "", decided: winner.scope_name ?? "" })
          : !person && t("attendanceSchedule.calendar.noSchedule", { scope: c.scope_name })}
      </p>}
      <MonthGrid
        label={t("attendanceSchedule.calendar.label", { scope: c.scope_name, month: monthText(month) })}
        weeks={weeks}
        weekdays={weeks[0]!.map(weekdayText)}
        inMonth={(d) => monthOf(d) === month}
        tone={(d) => tone(byDate.get(d))}
        cell={(d) => <DayCell d={byDate.get(d)} />}
      />
    </>
  );
}

function MonthHolidays({ c }: { c: Calendar }) {
  // A day off or a day without a schedule keeps its own kind and still carries the name.
  const days = c.days.filter((d) => d.holiday_name);
  return (
    <section aria-labelledby="att-month-hol">
      <SectionHead id="att-month-hol" level={3}>{t("attendanceSchedule.monthHolidays.title")}</SectionHead>
      {days.length ? (
        <ItemList label={t("attendanceSchedule.monthHolidays.title")} items={days.map((d) => ({ key: d.date, text: <><strong>{dateText(d.date)} {d.holiday_name}</strong>{HOLIDAY.has(d.kind) && <><br /><span className="muted">{t(`attendance.dayKind.${d.kind}`)}</span></>}</> }))} />
      ) : (
        <p className="muted">{t("attendanceSchedule.monthHolidays.none")}</p>
      )}
      {!c.holidays_loaded && <Banner tone="warn">{t("attendanceSchedule.monthHolidays.notLoaded")}</Banner>}
    </section>
  );
}
