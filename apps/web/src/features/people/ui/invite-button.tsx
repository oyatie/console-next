// SPDX-License-Identifier: LicenseRef-Proprietary
import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { UserPlus } from "lucide-react";
import { t } from "@console/i18n";
import { useMayInvite } from "../../../reference/authz/ui/use-can";
import { Button } from "../../../ui/button/button";
import { Muted } from "../../../ui/muted/muted";
import { linkedAccountQuery } from "./use-linked-account";

/**
 * Opens the accounts view's invite sheet with this person already chosen; absent for a reader the server would refuse. In its
 * place, for somebody who also works where the reader manages no accounts: who invites them.
 */
export function InviteButton({ employeeId, ...button }: { employeeId: string } & Pick<Parameters<typeof Button>[0], "className" | "disabled" | "size">) {
  const navigate = useNavigate();
  const mayInvite = useMayInvite();
  const account = useQuery({ ...linkedAccountQuery(employeeId), enabled: mayInvite });
  if (!mayInvite) return null;
  if (account.data?.works_elsewhere && !button.disabled) return <Muted>{t("accounts.code.works_elsewhere_too")}</Muted>;
  return (
    <Button {...button} onClick={() => void navigate({ to: "/people", search: { view: "accounts", act: "invite", employee: employeeId } })}>
      <UserPlus size={16} aria-hidden /> {t("people.account.invite")}
    </Button>
  );
}
