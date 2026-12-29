// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { t } from "@console/i18n";
import { modHint } from "../../../lib/mod-hint";
import { Band } from "../../../ui/band/band";
import { Button } from "../../../ui/button/button";
import { Kbd } from "../../../ui/kbd/kbd";
import type { PageState } from "../domain/month-state";
import { useMonthSaid, type Days } from "./use-month-said";
import s from "./records.module.css";

/** One thing the bar says, on one line, with the one way on from it. Cut short by its neighbours, it is whole as a title. */
export function BarLine({ children, tone, action }: { children: string; tone?: "danger"; action?: ReactNode }) {
  return <div className={tone ? `${s.barLine} t-danger` : s.barLine}><p title={children}>{children}</p>{action}</div>;
}

/** What a closed month says of a person's closed days, while others may still write: it goes with the selection, so here. */
export function ClosedDaysLine({ state, month, days }: { state: PageState; month: string; days?: Days }) {
  const { text, action } = useMonthSaid(state, month, days);
  return <BarLine action={action}>{text}</BarLine>;
}

type Props = {
  /** The lines, the one that matters most first. */
  children: ReactNode;
  /** Opens the chosen square's day record; absent while none is chosen. */
  onDay?: () => void;
  drafts: { count: number; refused: number };
  online: boolean;
  saveOpen: boolean;
  onSave: () => void;
};

/**
 * What the month table answers, in one strip under it that is always drawn and always as high. Said above the table, each
 * answer moved every row between two presses, and the second landed on the next person. The first line keeps its room the
 * longest, and a phone shows that one alone. At its end stand the chosen square's record and the way to save.
 */
export function MonthBar({ children, onDay, drafts, online, saveOpen, onSave }: Props) {
  return (
    <Band as="footer" edge="top" inset className={`${s.bar} t-xs`}>
      <div role="status" aria-atomic={false} className={s.barLines}>{children}</div>
      {onDay && <Button size="sm" className={s.nowrap} onClick={onDay}>{t("attendanceRecords.toolbar.day")} <Kbd keys="P" /></Button>}
      {drafts.count > 0 && (
        <>
          <bdi role="status" className={`muted ${s.nowrap}`}>{t("attendanceRecords.toolbar.unsaved", drafts)}</bdi>
          <Button size="sm" variant={saveOpen ? "secondary" : "primary"} className={s.nowrap} disabled={!online} onClick={onSave}>
            {t("attendanceRecords.toolbar.save")} <Kbd keys={modHint("S")} />
          </Button>
        </>
      )}
    </Band>
  );
}
