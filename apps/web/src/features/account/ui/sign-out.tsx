// SPDX-License-Identifier: LicenseRef-Proprietary
import { useNavigate } from "@tanstack/react-router";
import { LogOut } from "lucide-react";
import { t } from "@console/i18n";
import { CommandError } from "../../../lib/react/command-error";
import { useCommand } from "../../../lib/react/command";
import { Button } from "../../../ui/button/button";
import { signOutEverywhere, signOutHere } from "../api";
import s from "./account.module.css";

/** Out of this device, or out of all of them: the way to end a phone that is not in one's hand. */
export function SignOut() {
  const nav = useNavigate();
  const left = () => void nav({ to: "/login" });
  const everywhere = useCommand({ run: signOutEverywhere, onSuccess: left });
  return (
    <>
      <div className="row">
        <Button size="sm" variant="secondary" className={s.actionBtn} disabled={everywhere.isPending} onClick={() => everywhere.mutate(undefined)}>{t("account.logout.everywhere")}</Button>
        <Button size="sm" variant="secondary" className={s.actionBtn} onClick={() => void signOutHere().then(left)}>
          <LogOut size={16} aria-hidden /> {t("account.logout.here")}
        </Button>
      </div>
      <CommandError error={everywhere.error} />
    </>
  );
}
