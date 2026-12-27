// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { MoreHorizontal } from "lucide-react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { personName } from "../../../reference/person/present";
import { MenuButton } from "../../../ui/menu/menu-button";
import { cancelLinkRequest, checkedOnAccount, linkAccount, mySub, waitingLinksQuery } from "../api";
import { holdsLink } from "../domain/accounts";
import { ConfirmOnAccount } from "./account-reset";

type Waiting = components["schemas"]["WaitingAccountLink"];
/** Everything that shows a link between a login and an employee, or a request to change one. */
export const LINK_READS = ["/api/v1/directory", "/api/v1/users", "/api/v1/employees", "/api/v1/person-binding-reviews"] as const;

/** The link request about this login or this employee that waits for a second person; whoever manages logins approves it or takes it back. */
export function useWaitingLink({ userId, employeeId, enabled, onApprove, onRecorded }: {
  userId?: string; employeeId?: string; enabled: boolean; onApprove: (request: Waiting) => void; onRecorded: (message: string) => void;
}) {
  const q = useQuery({ ...waitingLinksQuery, enabled });
  const cancelled = () => t("people.account.requestCancelled");
  const cancel = useCommand({ run: cancelLinkRequest, invalidates: LINK_READS, onSuccess: () => onRecorded(cancelled()), announce: cancelled });
  const request = enabled ? q.data?.items.find((r) => r.user_id === userId || (employeeId !== undefined && r.employee_id === employeeId)) : undefined;
  const other = request?.user_id !== mySub();
  return {
    read: q,
    cancel,
    pending: request && {
      title: t("people.account.pending", {
        account: personName(request.user_name), employee: request.employee_name ?? t("accounts.unlinked"), requester: personName(request.requester_name),
      }),
      approve: other && request.requested_by !== mySub() ? () => onApprove(request) : undefined,
      cancel: other ? () => cancel.mutate(request.request_id) : undefined,
    },
  };
}

/** Taking the link away is rare and blocks no login, so it stands in the menu and asks once. */
export function UnlinkAccount({ u, onRecorded }: { u: { id: string; display_name: string }; onRecorded: (message: string) => void }) {
  const [open, setOpen] = useState(false);
  const name = personName(u.display_name);
  const said = (r: object) => t("account_link" in r ? "people.account.waiting" : "people.account.unlinked");
  const unlink = useCommand({
    run: () => checkedOnAccount(u.id, () => linkAccount(u.id, null), holdsLink(null)),
    invalidates: LINK_READS,
    onSuccess: (r) => (setOpen(false), onRecorded(said(r))),
    announce: said,
  });
  return (
    <>
      <MenuButton label={t("people.account.more")} icon={<MoreHorizontal size={16} aria-hidden />} caret={false}
        items={[{ id: "unlink", label: t("people.account.unlink"), text: t("people.account.unlink") }]} onAction={() => setOpen(true)} />
      <ConfirmOnAccount open={open} title={t("people.account.unlink")} consequence={t("people.account.unlink.consequence", { name })} commit={t("uiOverrideSheet.stepUp", { action: t("people.account.unlink.request") })} command={unlink} onClose={() => setOpen(false)} />
    </>
  );
}
