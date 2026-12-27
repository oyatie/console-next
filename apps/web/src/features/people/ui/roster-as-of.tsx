// SPDX-License-Identifier: LicenseRef-Proprietary
import { CalendarDays } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { Button } from "../../../ui/button/button";
import { DateInput } from "../../../ui/date/date-input";
import { PopoverButton } from "../../../ui/popover/popover-button";
import s from "./roster.module.css";

/** Compact Design D as-of date picker for evaluating the roster on any historical or future effective date. */
export function RosterAsOfControl({
  value,
  onChange,
}: {
  value?: string;
  onChange: (next: string | undefined) => void;
}) {
  const today = todayKst();
  const effective = value || today;
  const isHistorical = Boolean(value && value !== today);
  const triggerText = isHistorical
    ? `${t("roster.head.asof")} · ${fmtDate(effective)}`
    : `${t("roster.head.asof")} · ${t("roster.head.today")}`;

  return (
    <div className={s.asOfControl}>
      <PopoverButton
        chip
        wide
        label={triggerText}
        title={t("roster.head.asof")}
        trigger={
          <>
            <CalendarDays size={13} aria-hidden="true" />
            <bdi>{triggerText}</bdi>
          </>
        }
      >
        {(close) => (
          <div className={s.asOfPopover}>
            <DateInput
              value={effective}
              today={today}
              label={t("roster.head.asof")}
              onChange={(next, entered) => {
                if (!entered) return;
                onChange(!next || next === today ? undefined : next);
                close();
              }}
            />
            {isHistorical ? (
              <Button
                size="sm"
                variant="ghost"
                onClick={() => {
                  onChange(undefined);
                  close();
                }}
              >
                {t("roster.head.today")}
              </Button>
            ) : null}
          </div>
        )}
      </PopoverButton>
    </div>
  );
}
