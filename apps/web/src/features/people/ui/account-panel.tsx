import { useId, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { KeyRound, X } from "lucide-react";
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { Dialog } from "../../../ui/dialog";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { Receipt } from "../../../ui/receipt/receipt";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { useCommand } from "../../../lib/react/command";
import { get } from "../../../lib/query";
import { ACCOUNT_STATUS, EMPLOYEE_STATUS, label, labeled } from "../../../lib/labels";
import { PasskeyError } from "../../../lib/react/passkey-error";
import { checkedOnAccount, linkAccount, mySub, resetPasskeys, setAccountActive } from "../api";
import { holdsActive, holdsLink } from "../domain/accounts";
import { useIssueCode, type Issued } from "./use-issue-code";
import { useCan } from "../../../reference/authz/ui/use-can";
import { Sheet } from "../../../ui/sheet/sheet";
import { BindingEvidence, BindingReviewChip } from "./binding-evidence";
import { SignInId } from "./account-sign-in-id";
import { personLabel, personName } from "../../../reference/person/present";
import { personOption } from "../../../reference/person/ui/person-option";
import { PersonLabel, PersonRef } from "../../../reference/person/ui/person-label";
import { Muted } from "../../../ui/muted/muted";
import { EmptyState } from "../../../ui/empty-state";
import { readFailureText } from "../../../lib/refusal";
import { focusSoon } from "../../../lib/react/announce";
import { queryView } from "../../../lib/react/query-view";
import { AccountLinkEditor } from "./account-link-editor";

/** The facts the panel shows: a directory row or the account read on its own (which adds only `phone`). */
type User = components["schemas"]["DirectoryPerson"];
const INVALIDATES = ["/api/v1/directory", "/api/v1/users"] as const;
/** The account screens' words for their typed refusals (governance-01/22): `accounts.code.<code>`, else none. */
const own = (code: string | undefined) => {
  const id = `accounts.code.${code}`;
  return code && isMessageId(id) ? t(id) : undefined;
};
const codeOf = (e: unknown) => (typeof e === "object" && e !== null && "code" in e && typeof e.code === "string" ? e.code : undefined);


/**
 * One account, least destructive first (access, employee link, sign-in), account actions last. Read-only without
 * `user_manage`. `receipt` is the last recorded change to this account, shown at the head (role="status"). There are
 * no preset roles (governance-01): the access section links to what the account may do and to granting access.
 */
export function AccountPanel({ id, row, admin, receipt, embedded = false, onClose, onIssued, onRecorded }: {
  id: string;
  /** The account's row when the list has it loaded: its facts, so a reader outside the users read scope sees them. */
  row?: User;
  admin: boolean;
  receipt?: string;
  /** When hosted inside a `ListRecord` split detail pane, omit the outer Classic card chrome. */
  embedded?: boolean;
  onClose: () => void;
  onIssued: (r: Issued) => void;
  onRecorded: (message: string, focusId?: string) => void;
}) {
  // An account the list has not loaded (a deep link, the account just invited under a filter) is read on its own.
  const q = useQuery({ ...get("/api/v1/users/{id}", { params: { path: { id } } }), enabled: !row });
  const u = row ?? q.data;
  const [reviewOpen, setReviewOpen] = useState(false);
  const can = useCan();
  const body = (
    <>
      {reviewOpen && <Sheet open title={t("identity.binding.title")} onClose={() => setReviewOpen(false)} consequence={null} actions={<Button onClick={() => setReviewOpen(false)}>{t("uiSheet.close")}</Button>}>
        <BindingEvidence subjectId={id} />
      </Sheet>}
      {receipt && <Receipt state="recorded" message={receipt} />}
      {u ? <Sections u={u} admin={admin} onIssued={onIssued} onRecorded={onRecorded} /> : queryView(q) === "not-found" ? <EmptyState
        title={t("common.read.notFound.title")} reason={t("common.read.notFound.reason")}
        actions={<Link from="/people" to="/people" search={previous => ({ ...previous, sel: undefined })} className={buttonClass()}>{t("accounts.back")}</Link>}
      /> : <QueryState q={q}>{() => null}</QueryState>}
    </>
  );
  if (embedded) {
    return (
      <div id="acct-title" tabIndex={-1} className="stack">
        {can("employee_directory_manage", "branch") && (
          <div className="row">
            <BindingReviewChip subjectId={id} onOpen={() => setReviewOpen(true)} />
          </div>
        )}
        {body}
      </div>
    );
  }
  return (
    <aside className="card panel" aria-labelledby="acct-title">
      <div className="panel__head">
        <h2 id="acct-title" className="panel__title" tabIndex={-1}>{u ? personName(u.display_name) : t("accounts.title")}</h2>
        {can("employee_directory_manage", "branch") && <BindingReviewChip subjectId={id} onOpen={() => setReviewOpen(true)} />}
        <Button variant="ghost" onClick={onClose} aria-label={t("common.closePanel")}><X size={16} aria-hidden /></Button>
      </div>
      {body}
    </aside>
  );
}

function Sections({ u, admin, onIssued, onRecorded }: { u: User; admin: boolean; onIssued: (r: Issued) => void; onRecorded: (m: string, focusId?: string) => void }) {
  const st = labeled(ACCOUNT_STATUS, u.account_status);
  const issue = useIssueCode(onIssued);
  return (
    <>
      <dl className="kv">
        <dt>{t("accounts.field.status")}</dt>
        <dd><Chip tone={st.tone}>{st.label}</Chip> {!u.is_active && <Chip>{t("accounts.inactive")}</Chip>}</dd>
        <dt>{t("accounts.field.created")}</dt>
        <dd className="num">{fmtDateTime(u.created_at)}</dd>
      </dl>
      <Section title={t("accounts.section.access")}>
        {u.is_tenant_ops ? (
          <Muted>{t("accounts.access.ops")}</Muted>
        ) : (
          <div className="row">
            <Link to="/access/people/$accountId" params={{ accountId: u.id }}>{t("accounts.access.view")}</Link>
            {admin && u.is_active && <Link to="/access/people/$accountId" params={{ accountId: u.id }} search={{ grant: true }} className="btn" aria-label={t("people.label.grant", { name: personLabel(u).text })}>{t("accounts.access.grant")}</Link>}
          </div>
        )}
      </Section>
      <Section title={t("accounts.section.employee")}>
        <EmployeeLink u={u} admin={admin} onRecorded={onRecorded} />
      </Section>
      <Section title={t("accounts.section.signIn")}>
        <SignInId u={u} admin={admin} onRecorded={onRecorded} />
        <span>{t("accounts.signIn.passkey", { state: t(u.has_passkey ? "accounts.passkey.yes" : "accounts.passkey.no") })}</span>
        {admin && !u.has_passkey && u.is_active && (
          <>
            <Muted>{t("accounts.signIn.none")}</Muted>
            <div className="row">
              <Button disabled={issue.isPending} onClick={() => issue.mutate({ id: u.id, name: personName(u.display_name), branch: u.branch_ids[0], signInId: u.sign_in_id })}>
                <KeyRound size={16} aria-hidden /> {t("accounts.issueCode")}
              </Button>
            </div>
            <PasskeyError error={issue.error} />
          </>
        )}
      </Section>
      {admin && <Danger u={u} onIssued={onIssued} onRecorded={onRecorded} />}
    </>
  );
}

const Section = ({ title, children }: { title: string; children: ReactNode }) => (
  <section className="form" aria-label={title}>
    <h3 className="field__label">{title}</h3>
    {children}
  </section>
);

/** The linked employee record (a link to it), or a server search to link one; unlinking keeps both records. */
function EmployeeLink({ u, admin, onRecorded }: { u: User; admin: boolean; onRecorded: (m: string, focusId?: string) => void }) {
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<string | null>(null);
  const [pickedName, setPickedName] = useState("");
  const [changing, setChanging] = useState(false);
  const [tried, setTried] = useState(false);
  const changeId = useId();
  const found = useQuery({ ...get("/api/v1/employees", { params: { query: { search: query.trim(), limit: 20 } } }), enabled: admin && query.trim() !== "" });
  const options = found.isError ? [] : found.data?.items.filter((e) => e.id !== u.employee_id) ?? [];
  const link = useCommand({
    run: ({ employeeId, requestId }: { employeeId: string | null; requestId?: string }) => checkedOnAccount(u.id, () => linkAccount(u.id, employeeId, requestId), holdsLink(employeeId)),
    invalidates: [...INVALIDATES, "/api/v1/employees", "/api/v1/person-binding-reviews"],
    onSuccess: (r) => {
      if ("account_link" in r) onRecorded(t("people.account.waiting"));
      else {
        setChanging(false);
        onRecorded(r.employee_name ? t("accounts.employee.linked", { name: personName(u.display_name), employee: r.employee_name }) : t("accounts.employee.unlinked", { name: personName(u.display_name) }), changing ? changeId : undefined);
      }
    },
  });
  const pending = link.data && "account_link" in link.data ? link.data.account_link : undefined;
  const canChange = admin && u.id !== mySub();
  const error = <PasskeyError error={link.error} own={own} />;
  if (pending) return <>
    {u.employee_id && <PersonRef account={u} wrap />}
    <AccountLinkEditor busy={link.isPending} error={link.error} own={own} pending={{
      title: t("people.account.pending", {
        account: u.display_name,
        employee: pending.employee_id ? pickedName : t("accounts.unlinked"),
        requester: pending.requester_name,
      }),
      approve: canChange && pending.requested_by !== mySub()
        ? () => link.mutate({ employeeId: pending.employee_id, requestId: pending.request_id }) : undefined,
    }}
    />
  </>;
  if (u.employee_id && !changing)
    return (
      <div className="row">
        <PersonRef account={u} wrap />
        {canChange && <Button id={changeId} variant="ghost" disabled={link.isPending} onClick={() => setChanging(true)}>{t("accounts.employee.change")}</Button>}
        {canChange && <Button variant="ghost" disabled={link.isPending} onClick={() => link.mutate({ employeeId: null })}>{t("uiOverrideSheet.stepUp", { action: t("accounts.employee.unlink") })}</Button>}
        {error}
      </div>
    );
  if (!canChange) return <Muted>{t("accounts.unlinked")}</Muted>;
  return (
    <>
      {u.employee_id && <PersonRef account={u} wrap />}
      <AccountLinkEditor busy={link.isPending} error={link.error} own={own} focusPicker={changing} picker={{
        label: t("accounts.employee.pick"), query,
        onQueryChange: (value) => { setQuery(value); setPicked(null); setPickedName(""); setTried(false); },
        options: options.map((e) => ({ ...personOption(e, options), status: e.status ? label(EMPLOYEE_STATUS, e.status) : undefined })),
        value: picked,
        onChange: (id) => { setPicked(id); setPickedName(options.find((e) => e.id === id)?.name ?? ""); },
        group: t("accounts.employee.group"), loading: found.isFetching,
        readError: found.isError ? readFailureText(found.error) : undefined,
        empty: t("accounts.employee.none"),
      }}>
        {picked && <PersonLabel person={{ ...options.find((p) => p.id === picked), id: picked, employee_id: picked }} peers={options} />}
        {tried && picked === null && <span className="field__error" role="alert">{t("accounts.employee.pickError")}</span>}
        <div className="row">
          {found.isError && <Button onClick={() => void found.refetch()}>{t("common.retry")}</Button>}
          <Button disabled={link.isPending} onClick={() => (setTried(true), picked && link.mutate({ employeeId: picked }))}>{t("uiOverrideSheet.stepUp", { action: t(changing ? "accounts.employee.requestChange" : "accounts.employee.link") })}</Button>
          {changing && <Button disabled={link.isPending} onClick={() => { setChanging(false); setQuery(""); setPicked(null); setPickedName(""); setTried(false); focusSoon(changeId); }}>{t("common.cancel")}</Button>}
        </div>
      </AccountLinkEditor>
    </>
  );
}

/** Passkey reset and (de)activation: each confirms its consequence, and the irreversible ones ask for the admin's passkey. */
function Danger({ u, onIssued, onRecorded }: { u: User; onIssued: (r: Issued) => void; onRecorded: (m: string) => void }) {
  const [open, setOpen] = useState<"reset" | "deactivate" | null>(null);
  const meQ = useQuery({ ...get("/api/v1/users/me"), enabled: Boolean(u.is_tenant_ops && u.id !== mySub()) });
  const peerOpsForbidden = Boolean(u.is_tenant_ops && u.id !== mySub() && meQ.data && !meQ.data.is_tenant_ops);
  const resetDoneMessage = (r: Issued) =>
    r.delivered_to_recovery_contact
      ? t("accounts.reset.peerDelivered", { name: personName(u.display_name), masked: r.masked_contact ?? "—" })
      : t("accounts.reset.done", { name: personName(u.display_name) });
  const reset = useCommand({
    run: async (): Promise<Issued> => ({ name: personName(u.display_name), userId: u.id, reset: true, signInId: u.sign_in_id, ...(await resetPasskeys(u.id)) }),
    invalidates: INVALIDATES,
    onSuccess: (r) => (setOpen(null), onIssued(r), onRecorded(resetDoneMessage(r))),
    announce: (r) => resetDoneMessage(r),
    forget: true,
  });
  const toggle = useCommand({
    run: () => checkedOnAccount(u.id, () => setAccountActive(u.id, !u.is_active), holdsActive(!u.is_active)),
    invalidates: INVALIDATES,
    onSuccess: () => (setOpen(null), onRecorded(t(u.is_active ? "accounts.deactivated" : "accounts.activated", { name: personName(u.display_name) }))),
    announce: () => t(u.is_active ? "accounts.deactivated" : "accounts.activated", { name: personName(u.display_name) }),
  });
  const close = () => (setOpen(null), reset.reset(), toggle.reset());
  const confirm = open === "reset"
    ? { title: t("accounts.reset"), text: t("accounts.reset.consequence", { name: personName(u.display_name) }), commit: t("accounts.reset.commit"), cmd: reset }
    : { title: t("accounts.deactivate"), text: t("accounts.deactivate.consequence", { name: personName(u.display_name) }), commit: t("accounts.deactivate.commit"), cmd: toggle };
  // governance-22: the ops account and one's own account are never deactivated; the reason replaces the action.
  const keep = u.is_tenant_ops ? "accounts.deactivate.ops" : u.id === mySub() ? "accounts.deactivate.own" : null;
  return (
    <Section title={t("accounts.section.danger")}>
      <div className="row">
        {/* governance-02: one's own reset deletes the passkey in use (the solo ops holder's lockout); My account adds one. */}
        {u.is_active && u.has_passkey && (u.id === mySub() ? (
          <DisabledReason
            reason={t("accounts.reset.own")}
            remedy={<Link to="/account">{t("accounts.reset.ownFix")}</Link>}
            control={(c) => <Button variant="ghost-danger" {...c}>{t("accounts.reset")}</Button>}
          />
        ) : peerOpsForbidden ? (
          <DisabledReason
            reason={t("accounts.reset.peerOpsOnly")}
            control={(c) => <Button variant="ghost-danger" {...c}>{t("accounts.reset")}</Button>}
          />
        ) : <Button variant="ghost-danger" onClick={() => setOpen("reset")}>{t("accounts.reset")}</Button>)}
        {u.is_active && keep ? (
          <Muted>{t(keep)}</Muted>
        ) : u.is_active ? (
          <Button variant="ghost-danger" onClick={() => setOpen("deactivate")}>{t("accounts.deactivate")}</Button>
        ) : (
          <Button disabled={toggle.isPending} onClick={() => toggle.mutate(undefined)}>{t("accounts.activate")}</Button>
        )}
      </div>
      {open === null && <CommandError error={toggle.error} own={own} />}
      <Dialog open={open !== null} title={confirm.title} onClose={close} dismissable={!confirm.cmd.isPending}>
        <Muted>{confirm.text}</Muted>
        {own(codeOf(confirm.cmd.error)) ? <CommandError error={confirm.cmd.error} own={own} /> : <PasskeyError error={confirm.cmd.error} />}
        <div className="form__actions">
          <Button onClick={close} disabled={confirm.cmd.isPending}>{t("common.back")}</Button>
          <Button variant="danger" disabled={confirm.cmd.isPending} onClick={() => confirm.cmd.mutate(undefined)}>
            <KeyRound size={16} aria-hidden /> {confirm.commit}
          </Button>
        </div>
      </Dialog>
    </Section>
  );
}
