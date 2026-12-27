// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { linkAccount, mySub } from "../api";
import { focusSoon } from "../../../lib/react/announce";
import { useCommand } from "../../../lib/react/command";
import { QueryState } from "../../../lib/react/query-state";
import { ROLE, label } from "../../../lib/labels";
import { closedLogin, personName } from "../../../reference/person/present";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { directorySearch, useLinkedAccount } from "./use-linked-account";
import { BlockLogin } from "./account-block";
import { AccountLinkEditor } from "./account-link-editor";
import { LINK_READS, UnlinkAccount, useWaitingLink } from "./account-link-waiting";
import { IssuedCode } from "./account-issued-code";
import { IssueCode, ResetSignIn } from "./account-reset";
import type { Issued } from "./use-issue-code";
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
  const [issued, setIssued] = useState<Issued | null>(null);
  const navigate = useNavigate();
  const link = useCommand({
    run: ({ id, employeeId, requestId }: { id: string; employeeId: string | null; requestId?: string }) => linkAccount(id, employeeId, requestId),
    invalidates: LINK_READS,
    onSuccess: (result) => { if (!("account_link" in result)) setAccount(null); },
    announce: (result, { employeeId }) => ("account_link" in result ? t("people.account.waiting") : employeeId ? t("people.account.linked", { name: personName(result.display_name) }) : t("people.account.unlinked")),
  });
  // What was pressed is gone afterwards: reading goes on at the account itself.
  const land = () => focusSoon("person-account");
  const canChange = manage && linked?.id !== mySub();
  const { read: waiting, pending, cancel } = useWaitingLink({
    userId: linked?.id, employeeId: employee.id, enabled: canChange && mine.isSuccess,
    onRecorded: land,
    onApprove: (r) => link.mutate({ id: r.user_id, employeeId: r.employee_id, requestId: r.request_id }),
  });
  const shown = linked && t("person.account.linked", { name: personName(linked.display_name), roles: linked.roles.map((r) => label(ROLE, r)).join(", ") });
  return (
    <>
      {/* Until the account lookup succeeds, nothing is said about a link (a failed read is not "unlinked"). */}
      {!mine.isSuccess ? (
        <QueryState q={mine}>{() => null}</QueryState>
      ) : !canChange || linked ? (
        <div className="row" id="person-account" tabIndex={-1}>
          <span className="grow">{shown || t("accounts.unlinked")}</span>
          {linked && !linked.is_active && <Chip>{closedLogin(linked)}</Chip>}
          {/* Roles and scopes live with the account (E11-access): the person view says what this account can do and why. */}
          {canChange && linked && <>
            <Link className={buttonClass("ghost")} to="/access/people/$accountId" params={{ accountId: linked.id }}>{t("access.person.title")}</Link>
            {!pending && <UnlinkAccount u={linked} onRecorded={land} />}
          </>}
        </div>
      ) : null}
      {canChange && linked && <>
        {linked.is_active && !linked.has_passkey && <IssueCode u={linked} onIssued={setIssued} />}
        {/* No undo after an exit: a login for somebody who left follows the rehire. */}
        {(linked.is_active || employee.status !== "EXITED") && <div className="row">
          {linked.is_active && linked.has_passkey && <ResetSignIn u={linked} onIssued={setIssued} />}
          <BlockLogin u={linked} onRecorded={land} />
        </div>}
      </>}
      <IssuedCode issued={issued} onDone={() => (setIssued(null), land())} />
      {mine.isSuccess && <SelfAccountLink key={employee.id} employeeId={employee.id} employeeName={employee.name} offered={!linked && !!offer.data} />}
      <AccountLinkEditor busy={link.isPending || cancel.isPending} error={link.error ?? cancel.error} pending={pending}
        picker={mine.isSuccess && canChange && !linked && !offer.data ? {
          label: t("person.account.picker"), group: t("person.account.group"), query, onQueryChange: setQuery,
          options: candidates.map((p) => ({ id: p.id, name: personName(p.display_name), status: p.roles.map((r) => label(ROLE, r)).join(", ") })),
          value: account, onChange: setAccount, loading: found.isFetching, empty: t("person.account.empty"),
          escape: { kind: "add", label: t("people.account.invite"), onAdd: () => void navigate({ to: "/people", search: { view: "accounts", act: "invite", employee: employee.id } }) },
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
