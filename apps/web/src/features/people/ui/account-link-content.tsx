// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { linkAccount, mySub } from "../api";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { useMayInvite } from "../../../reference/authz/ui/use-can";
import { QueryState } from "../../../lib/react/query-state";
import { ROLE, label } from "../../../lib/labels";
import { closedLogin, personName } from "../../../reference/person/present";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { Muted } from "../../../ui/muted/muted";
import { directorySearch, useLinkedAccount } from "./use-linked-account";
import { AccountLinkEditor } from "./account-link-editor";
import { UnlinkAccount } from "./account-link-unlink";
import { LINK_READS, useWaitingLink } from "./use-waiting-link";
import { LoginActs } from "./account-login";
import { SelfAccountLink } from "./self-account-link";
import { selfBindingOffer } from "../api/self-binding";

type Employee = components["schemas"]["Employee"];

/**
 * The sign-in account linked to this employee. Unlinked: search open, unlinked accounts (the employee's
 * name is only the first query, nothing is picked for the user) and link one; none found leads to the
 * accounts view to invite one.
 */
export function AccountLinkContent({ employee, manage }: { employee: Employee; manage: boolean }) {
  const { mine, linked } = useLinkedAccount(employee);
  const offer = useQuery({ ...selfBindingOffer(employee.id), enabled: mine.isSuccess && !linked, retry: false });
  const [query, setQuery] = useState(employee.name);
  const found = useQuery({ ...directorySearch(query.trim()), enabled: manage && mine.isSuccess && !linked && query.trim().length > 0 });
  const candidates = found.data?.items.filter((p) => p.employee_link_status === "UNLINKED" && p.is_active && p.id !== mySub()) ?? [];
  const [account, setAccount] = useState<string | null>(null);
  const navigate = useNavigate();
  const mayInvite = useMayInvite();
  const link = useCommand({
    run: ({ id, employeeId, requestId }: { id: string; employeeId: string | null; requestId?: string }) => linkAccount(id, employeeId, requestId),
    invalidates: LINK_READS,
    onSuccess: (result) => { if (!("account_link" in result)) setAccount(null); },
    announce: (result, { employeeId }) => ("account_link" in result ? t("people.account.waiting") : employeeId ? t("people.account.linked", { name: personName(result.display_name) }) : t("people.account.unlinked")),
  });
  // What was pressed is gone afterwards: reading goes on at the account itself.
  const land = () => focusSoon("person-account");
  const elsewhere = mine.data?.works_elsewhere === true;
  const manages = manage && linked?.id !== mySub();
  const canChange = manages && !elsewhere;
  const { read: waiting, pending, cancel } = useWaitingLink({
    userId: linked?.id, employeeId: employee.id, enabled: canChange && mine.isSuccess,
    onRecorded: land,
    onApprove: (r) => link.mutate({ id: r.user_id, employeeId: r.employee_id, requestId: r.request_id }),
  });
  const roles = linked?.roles.map((r) => label(ROLE, r)).join(", ");
  const shown = linked && (roles ? t("person.account.linked", { name: personName(linked.display_name), roles }) : personName(linked.display_name));
  return (
    <>
      {/* Until the account lookup succeeds, nothing is said about a link (a failed read is not "unlinked"). */}
      {!mine.isSuccess ? (
        <QueryState q={mine}>{() => null}</QueryState>
      ) : !canChange || linked ? (
        <div className="row" id="person-account" tabIndex={-1}>
          <span className="grow">{shown || t("accounts.unlinked")}</span>
          {linked && !linked.is_active && <Chip>{closedLogin(linked)}</Chip>}
          {manage && elsewhere && <Muted>{t("accounts.code.works_elsewhere_too")}</Muted>}
          {/* Roles and scopes live with the account (E11-access): the person view says what this account can do and why. */}
          {manages && linked && <>
            <Link className={buttonClass("ghost")} to="/access/people/$accountId" params={{ accountId: linked.id }}>{t("access.person.title")}</Link>
            {!elsewhere && !pending && <UnlinkAccount u={linked} onRecorded={land} />}
          </>}
        </div>
      ) : null}
      {canChange && linked && <LoginActs u={linked} left={employee.status === "EXITED"} onRecorded={land} />}
      {mine.isSuccess && <SelfAccountLink key={employee.id} employeeId={employee.id} employeeName={employee.name} offered={!linked && !!offer.data} />}
      <AccountLinkEditor busy={link.isPending || cancel.isPending} error={link.error ?? cancel.error} pending={pending}
        picker={mine.isSuccess && canChange && !linked && !offer.data ? {
          label: t("person.account.picker"), group: t("person.account.group"), query, onQueryChange: setQuery,
          options: candidates.map((p) => ({ id: p.id, name: personName(p.display_name), status: p.roles.map((r) => label(ROLE, r)).join(", ") })),
          value: account, onChange: setAccount, loading: found.isFetching, empty: t("person.account.empty"),
          escape: !mayInvite ? undefined : { kind: "add", label: t("people.account.invite"), onAdd: () => void navigate({ to: "/people", search: { view: "accounts", act: "invite", employee: employee.id } }) },
        } : undefined}
      >
        {account && <div className="row">
          <Button variant="primary" disabled={link.isPending} onClick={() => link.mutate({ id: account, employeeId: employee.id })}>{t("uiOverrideSheet.stepUp", { action: t("people.account.link") })}</Button>
        </div>}
      </AccountLinkEditor>
      {waiting.error != null && <QueryState q={waiting}>{() => null}</QueryState>}
      {found.error != null && <QueryState q={found}>{() => null}</QueryState>}
    </>
  );
}
