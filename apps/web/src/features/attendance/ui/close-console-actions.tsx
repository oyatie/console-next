// SPDX-License-Identifier: LicenseRef-Proprietary
import { Fragment } from "react";
import { Link } from "@tanstack/react-router";
import { Check, CircleAlert, TriangleAlert } from "lucide-react";
import { t } from "@console/i18n";
import { leavePeriodText } from "../../../lib/leave-text";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button-base";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { daysBetween } from "../../../ui/date/days";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { HandoffState } from "../../../ui/handoff/handoff";
import { ItemList } from "../../../ui/item-list/item-list";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import type { AttendanceMonthCloseItem, ClosePreflight } from "../api";
import { closeCheckDetail, closeCheckLabel, dateText } from "../present";
import { useMayLock } from "./use-may-lock";
import s from "./attendance-console.module.css";

/** The way to the unlock of the lock behind the close, or who has it. */
function RequestUnlock({ lock }: { lock: string }) {
  const mayLock = useMayLock();
  if (!mayLock) return mayLock === false && t("attendanceClose.askLocks");
  return (
    <Link to="/people/period-locks" search={{ unlock: lock }} className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>
      {t("attendanceRecords.month.requestUnlock")}
    </Link>
  );
}

/** Who is without a record before the start, and on which days: a line for the people who share them, which opens the days. */
function BeforeStart({ groups, month }: { groups: NonNullable<ClosePreflight["before_start"]>; month: string }) {
  // The server names the first lines only.
  const rest = groups.filter(g => !g.named.length).reduce((n, g) => n + g.people, 0);
  return (
    <>
      {groups.filter(g => g.named.length).map(({ from, to, days, people, named }, i) => {
        const names = named.map(p => p.name).join(", "), more = people - named.length;
        const range = from === to ? dateText(from) : t("common.dateRange", { from: dateText(from), to: dateText(to) });
        const whole = days === daysBetween(from, to) + 1;
        return (
          <Fragment key={i}>
            {i > 0 && <br />}
            <Link to="/attendance" search={{ tab: "month", month, row: named[0]?.employee_id, from, to }}>
              {more ? t("attendanceClose.beforeStart.people", { names, more }) : names}
            </Link>{" "}
            {whole ? range : t("attendanceClose.beforeStart.days", { range, days })}
          </Fragment>
        );
      })}
      {rest > 0 && <><br />{t("attendanceClose.beforeStart.rest", { more: rest })}</>}
    </>
  );
}

export function CloseConsoleActions({
  row,
  workplace,
  activePreflight,
  preflightError,
  preflightPending,
  onRunPreflight,
  onOpenConfirm,
}: {
  row: AttendanceMonthCloseItem;
  /** The row's workplace; none for the whole company. */
  workplace: string | undefined;
  activePreflight: ClosePreflight | null;
  preflightError: unknown;
  preflightPending: boolean;
  onRunPreflight: () => void;
  onOpenConfirm: () => void;
}) {
  return (
    <>
      {row.close?.period_lock_id ? (
        <RecordPaneSection title={t("attendance.close.handoffTitle")}>
          <HandoffState
            title={t("attendance.close.handoffTitle")}
            from={{ who: t("attendance.close.closed"), note: t("attendance.close.handoffSummary") }}
            to={{
              who: t("attendanceRecords.month.requestUnlock"),
              note: <RequestUnlock lock={row.close.period_lock_id} />,
            }}
          />
        </RecordPaneSection>
      ) : null}
      {!row.closed ? (
        <RecordPaneSection title={t("attendance.close.preflightTitle")}>
          <CommandError error={preflightError} />
          {activePreflight && (
            <ItemList
              label={t("attendance.close.preflightTitle")}
              items={activePreflight.checks.map((c, i) => {
                // A warning passes yet is shown as one: pending leave with a count reads "warning", not "pass".
                const tone = c.warn ? "warn" : c.ok ? "ok" : "danger";
                const early = c.key === "before_start" && activePreflight.before_start?.length ? activePreflight.before_start : null;
                const month = activePreflight.month.slice(0, 7);
                const detail = early ? <BeforeStart groups={early} month={month} />
                  : c.key === "undecided" ? <><Link to="/attendance" search={{ tab: "month", month, wp: workplace }}>{t("attendance.tab.month")}</Link> · {closeCheckDetail(c)}</>
                  : closeCheckDetail(c);
                const undecided = c.key === "pending_leave" ? activePreflight.undecided_leave ?? [] : [];
                return {
                  key: `${c.key}-${c.mark ?? i}`,
                  tone,
                  mark: tone === "ok" ? <Check size={14} aria-hidden /> : tone === "warn" ? <TriangleAlert size={14} aria-hidden /> : <CircleAlert size={14} aria-hidden />,
                  text: <><strong>{closeCheckLabel(c)}</strong>{detail && <><br /><span className="muted">{detail}</span></>}
                    {undecided.map((leave, n) => <div key={`${n}-${leave.start_date}`} className="num"><bdi>{leave.name}</bdi> · {leavePeriodText(leave)}</div>)}</>,
                  end: (
                    <Chip tone={tone}>
                      {t(tone === "warn" ? "attendance.close.warningChip" : tone === "ok" ? "attendance.close.readyChip" : "attendance.close.blockerChip")}
                    </Chip>
                  ),
                };
              })}
            />
          )}
          <div className={s.paneActions}>
            <Button
              size="sm"
              variant="secondary"
              className={s.nowrap}
              disabled={preflightPending}
              onClick={onRunPreflight}
            >
              {t("attendance.close.preflightRun")}
            </Button>
            {activePreflight && !activePreflight.can_close ? (
              <DisabledReason
                reason={t("attendance.close.blockedReason")}
                control={props => (
                  <Button {...props} size="sm" variant="primary" className={s.nowrap}>
                    {t("attendance.close.confirmButton")}
                  </Button>
                )}
              />
            ) : (
              <Button
                size="sm"
                variant="primary"
                className={s.nowrap}
                disabled={preflightPending}
                onClick={onOpenConfirm}
              >
                {t("attendance.close.confirmButton")}
              </Button>
            )}
          </div>
        </RecordPaneSection>
      ) : null}
    </>
  );
}
