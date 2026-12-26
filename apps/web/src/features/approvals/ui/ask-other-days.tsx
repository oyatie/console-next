// SPDX-License-Identifier: LicenseRef-Proprietary
import { Suspense, useEffect, useState } from "react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { fetched } from "../../../lib/react/fetched";
import { useOtherDays } from "../../../reference/leave/ui/use-other-days";
import { askOtherDays, type ApprovalDocument } from "../api";
import { otherDaysState } from "../present";
import { DECISION_READS } from "./use-approval-decision";

const AskOtherDaysForm = fetched(() => import("./ask-other-days-form").then(m => m.AskOtherDaysForm));

/** Asking the applicant of a leave request, once, whether another day would do. The request waits on either way. */
export function useAskOtherDays(d: ApprovalDocument) {
  const [message, setMessage] = useState("");
  const other = useOtherDays(d.id.slice(d.id.indexOf(":") + 1));
  const command = useCommand({
    run: () => askOtherDays(d, { ...other.days, ...(message.trim() ? { message: message.trim() } : {}) }),
    invalidates: DECISION_READS,
    settle: true,
    announce: () => t("approvals.leave.otherDaysSent"),
  });
  const offered = d.my_actions.kind === "approve" && Boolean(d.my_actions.ask_other_days);
  useEffect(() => { if (offered) void AskOtherDaysForm.fetch(); }, [offered]);
  return {
    pending: command.isPending,
    complete: other.empty || other.days !== undefined,
    /** Why the decision waits a moment after this person's own question changed the request. */
    justAsked: (command.isPending || command.isSuccess) && d.leave?.other_days?.kept === false ? t("approvals.leave.otherDaysSent") : undefined,
    /** What stands in the button's place once the applicant was asked. */
    said: d.leave ? otherDaysState(d.leave) : undefined,
    action: offered ? {
      trigger: t("approvals.leave.otherDays"),
      title: t("approvals.leave.otherDays"),
      label: t("approvals.leave.otherDaysSend"),
      consequence: t("approvals.leave.otherDaysThen"),
      onSend: () => command.mutate(undefined),
    } : undefined,
    form: <Suspense fallback={null}><AskOtherDaysForm other={other} message={message} onMessage={setMessage} error={command.error} /></Suspense>,
  };
}
