// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { decideOvertimeDays, type OvertimeDay, type OvertimeDaysReceipt } from "../api";
import { cellKey } from "../domain/grid";
import { duration } from "../domain/minutes";

const REASONS = ["OWN", "NOT_ALLOWED", "MONTH_CLOSED", "NOT_OVER", "CHANGED"] as const;
export const amount = (count: number, minutes: number) => t("attendance.overtime.press.amount", { count, minutes: duration(minutes) });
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
