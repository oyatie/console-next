// SPDX-License-Identifier: LicenseRef-Proprietary
import { t, type MessageId } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";

export type PolicyDraftConfirmAction = "approve" | "reject" | "reopen";

const CONFIRM_COPY: Readonly<Record<PolicyDraftConfirmAction, { title: MessageId; body: MessageId; submit: MessageId }>> = {
  approve: {
    title: "accessPolicies.draft.confirmApproveTitle",
    body: "accessPolicies.draft.confirmApproveBody",
    submit: "accessPolicies.draft.approve",
  },
  reject: {
    title: "accessPolicies.draft.confirmRejectTitle",
    body: "accessPolicies.draft.confirmRejectBody",
    submit: "accessPolicies.draft.reject",
  },
  reopen: {
    title: "accessPolicies.draft.confirmReopenTitle",
    body: "accessPolicies.draft.confirmReopenBody",
    submit: "accessPolicies.draft.reopen",
  },
};

export function PolicyDraftConfirmDialog({
  action,
  pending,
  error,
  onClose,
  onConfirm,
}: {
  action: PolicyDraftConfirmAction;
  pending: boolean;
  error: unknown;
  onClose: () => void;
  onConfirm: () => void;
}) {
  const copy = CONFIRM_COPY[action];
  return (
    <Dialog open size="sm" dismissable={!pending} title={t(copy.title)} onClose={onClose}>
      <div>{t(copy.body)}</div>
      <CommandError error={error} />
      <div className="form__actions">
        <Button disabled={pending} onClick={onClose}>{t("common.cancel")}</Button>
        <Button variant={action === "reject" ? "danger" : "primary"} pending={pending} onClick={onConfirm}>
          {t(copy.submit)}
        </Button>
      </div>
    </Dialog>
  );
}
