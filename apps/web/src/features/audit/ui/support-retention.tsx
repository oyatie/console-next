// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { codeText } from "../../../lib/code-text";
import { KeyValue } from "../../../ui/key-value/key-value";
import { RecordSection } from "../../../ui/record/record-section";
import type { Lifecycle } from "../api";

function settingCode(code: string) {
  return codeText(`settingsHub.code.${code}`, code);
}

export function SupportRetentionSection({ policy }: { policy: NonNullable<Lifecycle["supportRetention"]> }) {
  const rows = [{
    key: "status",
    label: t("audit.lifecycle.state"),
    value: codeText(`audit.retention.status.${policy.status}`, policy.status),
  }];
  if (policy.triggerEvent) rows.push({
    key: "trigger", label: t("settingsHub.key.retention.support.trigger"), value: settingCode(policy.triggerEvent),
  });
  if (policy.days != null) rows.push({
    key: "duration", label: t("settingsHub.key.retention.support.days"),
    value: t("account.privacy.retention.days", { days: policy.days }),
  });
  if (policy.disposition) rows.push({
    key: "action", label: t("settingsHub.key.retention.support.disposition"), value: settingCode(policy.disposition),
  });
  if (policy.dueAt) rows.push({
    key: "due", label: t("audit.retention.eligibleAt"), value: fmtDateTime(policy.dueAt),
  });
  if (policy.appliedAt && policy.appliedDisposition) rows.push({
    key: "receipt", label: t("audit.retention.receipt"),
    value: settingCode(policy.appliedDisposition) + " · " + fmtDateTime(policy.appliedAt),
  });
  return (
    <RecordSection id="support-retention" title={t("desk.retention")}>
      <KeyValue items={rows} />
    </RecordSection>
  );
}
