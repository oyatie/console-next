// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { Check, CircleAlert, TriangleAlert } from "lucide-react";
import { t } from "@console/i18n";
import { leavePeriodText } from "../../../lib/leave-text";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button-base";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { HandoffState } from "../../../ui/handoff/handoff";
import { ItemList } from "../../../ui/item-list/item-list";
import { RecordPaneSection } from "../../../ui/patterns/list-record-parts";
import type { AttendanceMonthCloseItem, ClosePreflight } from "../api";
import { closeCheckDetail, closeCheckLabel } from "../present";
import s from "./attendance-console.module.css";

export function CloseConsoleActions({
  row,
  activePreflight,
  preflightError,
  preflightPending,
  onRunPreflight,
  onOpenConfirm,
  onOpenAmend,
}: {
  row: AttendanceMonthCloseItem;
  activePreflight: ClosePreflight | null;
  preflightError: unknown;
  preflightPending: boolean;
  onRunPreflight: () => void;
  onOpenConfirm: () => void;
  onOpenAmend: () => void;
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
              note: (
                <Link
                  to="/people/period-locks"
                  search={{ unlock: row.close.period_lock_id }}
                  className={buttonClass("secondary", { size: "sm", className: s.nowrap })}
                >
                  {t("attendanceRecords.month.requestUnlock")}
                </Link>
              ),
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
                const detail = closeCheckDetail(c);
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
      ) : (
        <div className={s.paneActions}>
          <Button
            size="sm"
            variant="secondary"
            className={s.nowrap}
            onClick={onOpenAmend}
          >
            {t("attendance.close.amendButton")}
          </Button>
        </div>
      )}
    </>
  );
}
