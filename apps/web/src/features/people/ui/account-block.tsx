// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { Muted } from "../../../ui/muted/muted";
import { CommandError } from "../../../lib/react/command-error";
import { useCommand } from "../../../lib/react/command";
import { personName } from "../../../reference/person/present";
import { checkedOnAccount, mySub, setAccountActive } from "../api";
import { holdsActive } from "../domain/accounts";
import { accountRefusal } from "../present";
import { ConfirmOnAccount } from "./account-reset";

type User = Pick<components["schemas"]["DirectoryPerson"], "id" | "display_name" | "is_active" | "is_tenant_ops">;

/** Blocks a login at once and opens it again. The block deletes the passkeys, so a stolen phone never comes back with the undo. */
export function BlockLogin({ u, onRecorded }: { u: User; onRecorded: (message: string) => void }) {
  const [open, setOpen] = useState(false);
  const name = personName(u.display_name);
  const done = () => t(u.is_active ? "accounts.deactivated" : "accounts.activated", { name });
  const toggle = useCommand({
    run: () => checkedOnAccount(u.id, () => setAccountActive(u.id, !u.is_active), holdsActive(!u.is_active)),
    invalidates: ["/api/v1/directory", "/api/v1/users"],
    onSuccess: () => (setOpen(false), onRecorded(done())),
    announce: done,
  });
  // governance-22: the ops login and one's own are never blocked; the reason replaces the action.
  const keep = u.is_tenant_ops ? "accounts.deactivate.ops" : u.id === mySub() ? "accounts.deactivate.own" : null;
  if (u.is_active && keep) return <Muted>{t(keep)}</Muted>;
  return (
    <>
      {u.is_active
        ? <Button variant="ghost-danger" onClick={() => setOpen(true)}>{t("accounts.deactivate")}</Button>
        : <Button disabled={toggle.isPending} onClick={() => toggle.mutate(undefined)}>{t("accounts.activate")}</Button>}
      {!open && <CommandError error={toggle.error} own={accountRefusal} />}
      <ConfirmOnAccount open={open} title={t("accounts.deactivate")} consequence={t("accounts.deactivate.consequence", { name })} commit={t("accounts.deactivate.commit")} command={toggle} onClose={() => setOpen(false)} />
    </>
  );
}
