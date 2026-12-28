// SPDX-License-Identifier: LicenseRef-Proprietary
import { useNavigate } from "@tanstack/react-router";
import { UserPlus } from "lucide-react";
import { t } from "@console/i18n";
import { useMayInvite } from "../../../reference/authz/ui/use-can";
import { Button } from "../../../ui/button/button";

/** Opens the accounts view's invite sheet with this person already chosen; absent for a reader the server would refuse. */
export function InviteButton({ employeeId, ...button }: { employeeId: string } & Pick<Parameters<typeof Button>[0], "className" | "disabled" | "size">) {
  const navigate = useNavigate();
  if (!useMayInvite()) return null;
  return (
    <Button {...button} onClick={() => void navigate({ to: "/people", search: { view: "accounts", act: "invite", employee: employeeId } })}>
      <UserPlus size={16} aria-hidden /> {t("people.account.invite")}
    </Button>
  );
}
