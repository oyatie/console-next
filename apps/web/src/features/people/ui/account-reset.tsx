// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { KeyRound } from "lucide-react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { Muted } from "../../../ui/muted/muted";
import { useCommand } from "../../../lib/react/command";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { get } from "../../../lib/query";
import { personName } from "../../../reference/person/present";
import { mySub, resetPasskeys } from "../api";
import { accountRefusal } from "../present";
import { useIssueCode, type Issued } from "./use-issue-code";

type User = Pick<components["schemas"]["DirectoryPerson"], "id" | "display_name" | "sign_in_id" | "is_tenant_ops" | "branch_ids">;

/** A login without a passkey: only a sign-in code lets the person in. */
export function IssueCode({ u, onIssued }: { u: User; onIssued: (r: Issued) => void }) {
  const issue = useIssueCode(onIssued);
  return (
    <>
      <Muted>{t("accounts.signIn.none")}</Muted>
      <div className="row">
        <Button disabled={issue.isPending} onClick={() => issue.mutate({ id: u.id, name: personName(u.display_name), branch: u.branch_ids[0], signInId: u.sign_in_id })}>
          <KeyRound size={16} aria-hidden /> {t("accounts.issueCode")}
        </Button>
      </div>
      <PasskeyError error={issue.error} own={accountRefusal} />
    </>
  );
}

/** A lost phone in one step: the login's passkeys and open sessions end and a new sign-in code is shown. */
export function ResetSignIn({ u, onIssued, onRecorded }: { u: User; onIssued: (r: Issued) => void; onRecorded?: (message: string) => void }) {
  const [open, setOpen] = useState(false);
  const own = u.id === mySub();
  const name = personName(u.display_name);
  const me = useQuery({ ...get("/api/v1/users/me"), enabled: Boolean(u.is_tenant_ops && !own) });
  const done = (r: Issued) => r.delivered_to_recovery_contact ? t("accounts.reset.peerDelivered", { name, masked: r.masked_contact ?? "—" }) : t("accounts.reset.done", { name });
  const reset = useCommand({
    run: async (): Promise<Issued> => ({ name, userId: u.id, reset: true, signInId: u.sign_in_id, ...(await resetPasskeys(u.id)) }),
    invalidates: ["/api/v1/directory", "/api/v1/users", "/api/v1/me/action-inbox"],
    onSuccess: (r) => (setOpen(false), onIssued(r), onRecorded?.(done(r))),
    announce: done,
    forget: true,
  });
  // governance-02: one's own reset deletes the passkey in use (the solo ops holder's lockout); My account adds one.
  if (own) return (
    <DisabledReason
      reason={t("accounts.reset.own")}
      remedy={<Link to="/account">{t("accounts.reset.ownFix")}</Link>}
      control={(c) => <Button {...c}>{t("accounts.reset")}</Button>}
    />
  );
  if (u.is_tenant_ops && me.data && !me.data.is_tenant_ops) return (
    <DisabledReason reason={t("accounts.reset.peerOpsOnly")} control={(c) => <Button {...c}>{t("accounts.reset")}</Button>} />
  );
  return (
    <>
      <Button onClick={() => setOpen(true)}>{t("accounts.reset")}</Button>
      <ConfirmOnAccount open={open} title={t("accounts.reset")} consequence={t(u.is_tenant_ops ? "accounts.reset.peerConsequence" : "accounts.reset.consequence", { name })} commit={t("accounts.reset.commit")} command={reset} onClose={() => setOpen(false)} />
    </>
  );
}

/** An irreversible step on a login: its consequence, then the administrator's passkey. */
export function ConfirmOnAccount({ open, title, consequence, commit, command, onClose }: {
  open: boolean; title: string; consequence: string; commit: string; onClose: () => void;
  command: { isPending: boolean; error: unknown; reset: () => void; mutate: (none: undefined) => void };
}) {
  const close = () => (onClose(), command.reset());
  return (
    <Dialog open={open} title={title} onClose={close} dismissable={!command.isPending}>
      <Muted>{consequence}</Muted>
      <PasskeyError error={command.error} own={accountRefusal} />
      <div className="form__actions">
        <Button onClick={close} disabled={command.isPending}>{t("common.back")}</Button>
        <Button variant="danger" disabled={command.isPending} onClick={() => command.mutate(undefined)}>
          <KeyRound size={16} aria-hidden /> {commit}
        </Button>
      </div>
    </Dialog>
  );
}
