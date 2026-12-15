// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button-base";
import { Composer } from "../../../ui/composer/composer";
import { Field, TextInput } from "../../../ui/field/field";
import { recordDeclaredOvertimeDecision } from "../api";
import { duration } from "../domain/minutes";
import { dateText, refusalText } from "../present";

/**
 * The overtime still open on a day recorded as hours has no window to choose: an approver of the person approves its
 * minutes for the day's entry, with a reason. Shown only to someone who may decide overtime.
 */
export function DeclaredOvertimeApproval(props: { employee: string; date: string; entryId: string; open: number }) {
  const access = useQuery(myAccessQuery);
  const [composing, setComposing] = useState(false);
  if (!access.data || accessRefusal(access.data, { domain: "attendance", level: "approve" }) !== null) return null;
  return <>
    <Button onClick={() => setComposing(true)}>{t("attendance.overtime.declared.approve")}</Button>
    {composing && <ApprovalSheet {...props} onClose={() => setComposing(false)} />}
  </>;
}

function ApprovalSheet({ employee, date, entryId, open, onClose }: { employee: string; date: string; entryId: string; open: number; onClose: () => void }) {
  const [reason, setReason] = useState("");
  const command = useCommand({
    run: (body: { reason: string }, key) => recordDeclaredOvertimeDecision(employee, { work_date: date, entry_id: entryId, reason: body.reason }, key),
    invalidates: ["/api/v1/attendance"],
    awaitFirstRead: true,
    announce: () => t("attendance.overtime.decision.recorded"),
    onSuccess: onClose,
  });
  return <Composer open title={t("attendance.overtime.declared.title", { open: duration(open), date: dateText(date) })}
    action={{ kind: "attendanceOvertimeDecision", mode: "record" }} onClose={onClose}
    error={command.error} notice={<CommandError error={command.error} own={refusalText} />} pending={command.isPending}
    dirty={Boolean(reason)} blocked={reason.trim() ? undefined : { reason: t("attendance.overtime.declared.required") }}
    onSubmit={() => command.mutate({ reason: reason.trim() })}>
    <Field label={t("attendance.overtime.decision.reason")} required>{props => <TextInput {...props} maxLength={2000} value={reason} onChange={e => setReason(e.target.value)} />}</Field>
  </Composer>;
}
