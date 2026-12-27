// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { Button } from "../../../ui/button/button-base";
import type { ButtonSize } from "../../../ui/button/button-class";
import { decideOvertimeDays, refusalCode, type OvertimeDay, type OvertimeDaysReceipt } from "../api";
import { cellKey } from "../domain/grid";
import { duration } from "../domain/minutes";
import { refusalText } from "../present";
import s from "./records.module.css";

// Needed only after a refusal for an unlinked account.
const LinkMyRecord = lazy(() => chunk(import("../../../reference/person/ui/link-my-record")).then((m) => ({ default: m.LinkMyRecord })));

const REASONS = ["OWN", "NOT_ALLOWED", "MONTH_CLOSED", "NOT_OVER", "CHANGED"] as const;
const amount = (count: number, minutes: number) => t("attendance.overtime.press.amount", { count, minutes: duration(minutes) });
const toldText = (undo: boolean, done: OvertimeDaysReceipt) =>
  [
    done.days > 0 && t(`attendance.overtime.press.done.${undo ? "undo.POST_APPROVED" : "POST_APPROVED"}`, { amount: amount(done.days, done.minutes) }),
    ...REASONS.map((reason) => {
      const count = done.left_out.filter((d) => d.reason === reason).length;
      return count > 0 && t(`attendance.overtime.press.leftOut.${reason}`, { count });
    }),
  ].filter(Boolean).join(" · ");

/** Decides the minutes outside the plan on the chosen days in one press, and takes that press back; `onPress` follows either. */
export function useOvertimePress(onPress?: () => void) {
  const access = useQuery(myAccessQuery);
  const [told, setTold] = useState<{ text: string; action?: { label: string; onPress: () => void } } | null>(null);
  const command = useCommand({
    run: decideOvertimeDays,
    invalidates: ["/api/v1/attendance"],
    awaitFirstRead: true,
    onSuccess: (done, { undo = false, days }) => {
      const leftOut = new Set(done.left_out.map((d) => cellKey(d.employee_id, d.work_date)));
      const decided = days.filter((d) => !leftOut.has(cellKey(d.employee_id, d.work_date)));
      setTold({
        text: toldText(undo, done),
        action: !undo && decided.length > 0
          ? { label: t("attendance.overtime.press.undo.last"), onPress: () => decide(decided, true) }
          : undefined,
      });
    },
  });
  const decide = (days: OvertimeDay[], undo = false) => {
    setTold(null);
    command.mutate({ action: "POST_APPROVED", days, ...(undo ? { undo } : {}) });
    onPress?.();
  };
  return {
    decide,
    told,
    error: command.error,
    reset: command.reset,
    pending: command.isPending,
    may: access.data !== undefined && accessRefusal(access.data, { domain: "attendance", level: "approve" }) === null,
  };
}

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
