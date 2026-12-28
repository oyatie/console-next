// SPDX-License-Identifier: LicenseRef-Proprietary
import { personName } from "../../../reference/person/present";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { linkAccount, mySub } from "../api";
import { useCommand } from "../../../lib/react/command";
import { useMayInvite } from "../../../reference/authz/ui/use-can";
import { QueryState } from "../../../lib/react/query-state";
import { ROLE, label } from "../../../lib/labels";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Muted } from "../../../ui/muted/muted";
import { directorySearch, useLinkedAccount } from "./use-linked-account";
import { AccountLinkEditor } from "./account-link-editor";
import { SelfAccountLink } from "./self-account-link";
import { selfBindingOffer } from "../api/self-binding";
import { focusSoon } from "../../../lib/react/announce";
import { Chip } from "../../../ui/chip";
import { LoginActs } from "./account-login";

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
    run: ({ id, requestId }: { id: string | null; requestId?: string }) => linkAccount(id ?? linked!.id, id ? employee.id : null, requestId),
    invalidates: ["/api/v1/directory", "/api/v1/employees"],
    onSuccess: (result) => { if (!("account_link" in result)) setAccount(null); },
    announce: (result, { id }) => ("account_link" in result ? t("people.account.waiting") : id ? t("people.account.linked", { name: personName(candidates.find((p) => p.id === id)?.display_name) }) : t("people.account.unlinked")),
  });
  const pending = link.data && "account_link" in link.data && link.data.account_link?.status === "PENDING" ? link.data.account_link : undefined;
  const elsewhere = mine.data?.works_elsewhere === true;
  const manages = manage && linked?.id !== mySub();
  const canChange = manages && !elsewhere;
  const shown = linked && t("person.account.linked", { name: personName(linked.display_name), roles: linked.roles.map((r) => label(ROLE, r)).join(", ") });
  return (
    <>
      {/* Until the account lookup succeeds, nothing is said about a link (a failed read is not "unlinked"). */}
      {!mine.isSuccess ? (
        <QueryState q={mine}>{() => null}</QueryState>
      ) : !canChange || linked ? (
        <div className="row" id="person-account" tabIndex={-1}>
          <span className="grow">{shown || t("accounts.unlinked")}</span>
          {linked && !linked.is_active && <Chip>{t("accounts.inactive")}</Chip>}
          {manage && elsewhere && <Muted>{t("accounts.code.works_elsewhere_too")}</Muted>}
          {/* Roles and scopes live with the account (E11-access): the person view says what this account can do and why. */}
          {manages && linked && <>
            <Link className={buttonClass("ghost")} to="/access/people/$accountId" params={{ accountId: linked.id }}>{t("access.person.title")}</Link>
            {!elsewhere && !pending && <Button variant="ghost" disabled={link.isPending} onClick={() => link.mutate({ id: null })}>{t("uiOverrideSheet.stepUp", { action: t("people.account.unlink") })}</Button>}
          </>}
        </div>
      ) : null}
      {canChange && linked && <LoginActs u={linked} left={employee.status === "EXITED"} onRecorded={() => focusSoon("person-account")} />}
      {mine.isSuccess && <SelfAccountLink key={employee.id} employeeId={employee.id} employeeName={employee.name} offered={!linked && !!offer.data} />}
      <AccountLinkEditor busy={link.isPending} error={link.error}
        pending={pending ? {
          title: t("people.account.pending", {
            account: personName(link.data?.display_name),
            employee: pending.employee_id ? employee.name : t("accounts.unlinked"), requester: pending.requester_name,
          }),
          approve: pending.requested_by !== mySub()
            ? () => link.mutate({ id: pending.employee_id ? pending.user_id : null, requestId: pending.request_id }) : undefined,
        } : undefined}
        picker={mine.isSuccess && canChange && !linked && !offer.data ? {
          label: t("person.account.picker"), group: t("person.account.group"), query, onQueryChange: setQuery,
          options: candidates.map((p) => ({ id: p.id, name: personName(p.display_name), status: p.roles.map((r) => label(ROLE, r)).join(", ") })),
          value: account, onChange: setAccount, loading: found.isFetching, empty: t("person.account.empty"),
          escape: !mayInvite ? undefined : { kind: "add", label: t("people.account.invite"), onAdd: () => void navigate({ to: "/people", search: { view: "accounts", act: "invite", employee: employee.id } }) },
        } : undefined}
      >
        {account && <div className="row">
          <Button variant="primary" disabled={link.isPending} onClick={() => link.mutate({ id: account })}>{t("uiOverrideSheet.stepUp", { action: t("people.account.link") })}</Button>
        </div>}
      </AccountLinkEditor>
      {found.error != null && <QueryState q={found}>{() => null}</QueryState>}
    </>
  );
}
