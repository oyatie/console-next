// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { todayKst } from "../../../lib/pure/today";
import { CommandError } from "../../../lib/react/command-error";
import { OtherDaysField } from "../../../reference/leave/ui/other-days-field";
import type { OtherDays } from "../../../reference/leave/ui/use-other-days";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";

/** The day an approver suggests and what they write to the applicant; either may be left out. */
export function AskOtherDaysForm({ other, message, onMessage, error }: { other: OtherDays; message: string; onMessage: (message: string) => void; error: unknown }) {
  return (
    <>
      <OtherDaysField other={other} label={t("approvals.leave.otherDaysDay")} min={todayKst()} optional />
      <Field label={t("approvals.leave.timeChangeMessage")} required={false}>
        {props => <TextArea {...props} maxLength={500} value={message} onChange={event => onMessage(event.target.value)} />}
      </Field>
      <CommandError error={error} />
    </>
  );
}
