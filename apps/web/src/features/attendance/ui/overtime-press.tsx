// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button-base";
import type { ButtonSize } from "../../../ui/button/button-class";
import type { OvertimeDay } from "../api";
import { refusalText } from "../present";
import { amount, type useOvertimePress } from "./use-overtime-press";
import s from "./records.module.css";

type Press = ReturnType<typeof useOvertimePress>;

/** Shown only where a chosen day has minutes to decide and the reader may decide overtime. */
export function OvertimePress({ press, days, undo = false, size }: { press: Press; days: OvertimeDay[]; undo?: boolean; size?: ButtonSize }) {
  if (!press.may || days.length === 0) return null;
  return (
    <Button size={size} pending={press.pending} onClick={() => press.decide(days, undo)}>
      {t(`attendance.overtime.press.${undo ? "undo.POST_APPROVED" : "POST_APPROVED"}`, { amount: amount(days.length, days.reduce((sum, d) => sum + d.minutes, 0)) })}
    </Button>
  );
}

/** What the last press did or why it did nothing, with its undo unless the reader has one beside it. */
export function OvertimeTold({ press, undo = true }: { press: Press; undo?: boolean }) {
  return (
    <>
      <CommandError error={press.error} own={refusalText} />
      {press.told && (
        <div className={s.filterPair}>
          <div role="status" className="muted t-sm">{press.told.text}</div>
          {undo && press.told.action && <Button size="sm" variant="ghost" onClick={press.told.action.onPress}>{press.told.action.label}</Button>}
        </div>
      )}
    </>
  );
}
