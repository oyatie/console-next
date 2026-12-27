// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button-base";
import type { ButtonSize } from "../../../ui/button/button-class";
import { refusalCode, type OvertimeDay } from "../api";
import { refusalText } from "../present";
import { amount, type useOvertimePress } from "./use-overtime-press";
import s from "./records.module.css";

// Needed only after a refusal for an unlinked account.
const LinkMyRecord = lazy(() => chunk(import("../../../reference/person/ui/link-my-record")).then((m) => ({ default: m.LinkMyRecord })));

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

/** Why the last press did nothing. */
export function OvertimeRefused({ press }: { press: Press }) {
  return (
    <>
      <CommandError error={press.error} own={refusalText} />
      {refusalCode(press.error) === "overtime_approver_employee_required" && <Suspense fallback={null}><LinkMyRecord onLinked={press.reset} /></Suspense>}
    </>
  );
}

/** What the last press did or why it did nothing, with its undo unless the reader has one beside it. */
export function OvertimeTold({ press, undo = true }: { press: Press; undo?: boolean }) {
  return (
    <>
      <OvertimeRefused press={press} />
      {press.told && (
        <div className={s.filterPair}>
          <p role="status" className="muted">{press.told.text}</p>
          {undo && press.told.action && <Button size="sm" variant="ghost" onClick={press.told.action.onPress}>{press.told.action.label}</Button>}
        </div>
      )}
    </>
  );
}
