// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import type { ComponentProps } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { lastDay } from "../../../lib/last-day";
import { CommandError } from "../../../lib/react/command-error";
import { useCommand } from "../../../lib/react/command";
import { personName } from "../../../reference/person/present";
import { Button } from "../../../ui/button/button";
import { KeyValue } from "../../../ui/key-value/key-value";
import { checkedOnAccount, mySub, setAccountActive } from "../api";
import { holdsActive } from "../domain/accounts";
import { accountRefusal } from "../present";
import { BlockLogin } from "./account-block";
import { IssuedCode } from "./account-issued-code";
import { IssueCode, ResetSignIn } from "./account-reset";
import type { Issued } from "./use-issue-code";

type User = ComponentProps<typeof IssueCode>["u"] & ComponentProps<typeof BlockLogin>["u"] & Pick<components["schemas"]["DirectoryPerson"], "former_until" | "has_passkey">;

/** What an administrator does to somebody else's login: a new phone's code, and the block with its undo. */
export function LoginActs({ u, left, onRecorded }: { u: User; left: boolean; onRecorded: () => void }) {
  const [issued, setIssued] = useState<Issued | null>(null);
  if (u.id === mySub()) return null;
  return (
    <>
      {/* No code to hand over for an ops account: only its reset sends one, to the recovery contact. */}
      {u.is_active && !u.has_passkey && !u.is_tenant_ops && <IssueCode u={u} onIssued={setIssued} />}
      {/* No undo after an exit: a login for somebody who left follows the rehire. */}
      {(u.is_active || !left) && <div className="row">
        {u.is_active && (u.has_passkey || u.is_tenant_ops) && <ResetSignIn u={u} onIssued={setIssued} />}
        <BlockLogin u={u} onRecorded={onRecorded} />
      </div>}
      {u.former_until && <OwnPapers u={u} until={u.former_until} onRecorded={onRecorded} />}
      <IssuedCode issued={issued} onDone={() => (setIssued(null), onRecorded())} />
    </>
  );
}

/** Until when somebody who left opens their own pay slips and certificates; the passkey the end asks for is its question. */
function OwnPapers({ u, until, onRecorded }: { u: User; until: string; onRecorded: () => void }) {
  const end = useCommand({
    run: () => checkedOnAccount(u.id, () => setAccountActive(u.id, false), holdsActive(false)),
    invalidates: ["/api/v1/directory", "/api/v1/users"],
    onSuccess: onRecorded,
    announce: () => t("accounts.papers.ended", { name: personName(u.display_name) }),
  });
  return (
    <>
      <KeyValue items={[{
        key: "papers", label: t("accounts.papers"), value: t("accounts.papers.until", { date: lastDay(until) }),
        action: <Button variant="ghost-danger" disabled={end.isPending} onClick={() => end.mutate(undefined)}>{t("accounts.papers.end")}</Button>,
      }]} />
      <CommandError error={end.error} own={accountRefusal} />
    </>
  );
}
