// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { MoreHorizontal } from "lucide-react";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { personName } from "../../../reference/person/present";
import { MenuButton } from "../../../ui/menu/menu-button";
import { checkedOnAccount, linkAccount } from "../api";
import { holdsLink } from "../domain/accounts";
import { ConfirmOnAccount } from "./account-reset";
import { LINK_READS } from "./use-waiting-link";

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
