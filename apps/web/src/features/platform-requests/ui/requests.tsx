// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime, fmtNumber } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { TextArea } from "../../../ui/field/text-area";
import { SelectField } from "../../../ui/select/select-field";
import { DecisionField, FeatureDecision } from "./feature-decision";
import { TriageFilters } from "./waiting-filters";
import { ReplyAssignment } from "./reply-assignment";
import { Composer } from "../../../ui/composer/composer";
import { customers, conversation, personal, queue, redact, submit, verify, waitingForReply, type Draft, type RedactionReason, type RequestEvent, type WaitingFilters } from "../api";
import s from "./requests.module.css";

type Category = Draft["category"];
const categoryName = (type: Category) => t(type === "FEATURE" ? "cases.feature" : "cases.support");
const actionName = (action: RequestEvent["action"]) => ({
  OPEN: t("cases.opened"), REPLY: t("cases.replied"), RESOLVE: t("cases.resolved"), REOPEN: t("cases.reopened"),
})[action];

type Props = { onClose: () => void };
type Customer = { id: string; name: string; requestId?: string };
type Org = { id: string; name: string; slug: string; status: string };
// Staff keep answering a suspended customer; an archived one is gone from the worklist.
const served = (org: Org) => org.slug !== "platform" && (org.status === "ACTIVE" || org.status === "SUSPENDED");
const customerLabel = (org: Org) =>
  org.name + " (" + org.slug + ")" + (org.status === "SUSPENDED" ? " · " + t("enum.tenantStatus.SUSPENDED") : "");
const tooMany = (code: string) => code === "too_many_requests" ? t("cases.tooMany") : undefined;

type Worklist = { pages: string[]; filters: WaitingFilters };

export function PlatformRequests({ operator, onClose }: Props & { operator: boolean }) {
  const [selected, select] = useState<Customer>();
  const [worklist, setWorklist] = useState<Worklist>({ pages: [], filters: {} });
  const [returnTo, setReturnTo] = useState<Customer>();
  if (!operator) return <Conversation onClose={onClose} />;
  if (selected) return <Conversation key={selected.id} org={selected} onClose={onClose}
    change={() => { setReturnTo(selected); select(undefined); }} />;
  return <WaitingCustomers onClose={onClose} select={select} worklist={worklist} update={setWorklist} returnTo={returnTo} />;
}

function WaitingCustomers({ onClose, select, worklist, update, returnTo }: Props & {
  select: (customer: Customer) => void;
  worklist: Worklist;
  update: (next: Worklist) => void;
  returnTo?: Customer;
}) {
  const { pages, filters } = worklist;
  const setPages = (next: string[]) => update({ pages: next, filters });
  const restore = useRef(returnTo);
  const target = useRef<HTMLButtonElement>(null);
  const heading = useRef<HTMLElement>(null);
  const used = useRef<HTMLElement>(undefined);
  const accounts = useQuery({ ...customers, refetchOnMount: "always" });
  const receipts = useQuery({
    ...waitingForReply(pages.at(-1), filters), gcTime: 0, refetchOnMount: "always", placeholderData: undefined,
  });
  const loaded = !receipts.isFetching && !accounts.isFetching && receipts.isSuccess && accounts.isSuccess;
  // Colleagues can answer a later page's rows while it is open: step back to the last page that has any.
  const emptied = loaded && pages.length > 0 && !receipts.data.items.length;
  useEffect(() => {
    if (emptied) update({ pages: pages.slice(0, -1), filters });
  });
  useEffect(() => {
    if (!loaded || emptied) return;
    const frame = requestAnimationFrame(() => {
      // Paging or a claim can remove the control just used, and the dialog then focuses its Close button.
      if (restore.current) (target.current ?? heading.current)?.focus();
      else if (used.current?.isConnected === false) heading.current?.focus();
      restore.current = undefined;
    });
    return () => cancelAnimationFrame(frame);
  }, [loaded, emptied]);
  const refresh = () => {
    void accounts.refetch();
    if (pages.length) setPages([]);
    else void receipts.refetch();
  };
  return (
    <Composer open title={t("cases.queue")} onClose={onClose} action={{ kind: "platformRequest", mode: "caseReply" }}
      consequence={t("cases.vendorNote")}>
      <QueryState q={accounts}>{rows => {
        const active = rows.filter(served);
        const byId = new Map(active.map(org => [org.id, org]));
        return <div className="form" onFocus={e => { used.current = e.target; }} onBlur={() => { used.current = undefined; }}>
          <div className="row">
            <strong ref={heading} role="heading" aria-level={3} tabIndex={-1}>{t("cases.waiting")}</strong>
            <Button size="sm" pending={receipts.isFetching || accounts.isFetching} onClick={refresh}>{t("cases.refresh")}</Button>
          </div>
          <TriageFilters filters={filters} change={next => update({ filters: next, pages: [] })} />
          <QueryState q={receipts} compact>{data => <>
            {!data.items.length && !pages.length && <p>{filters.assignment || filters.min_wait_minutes
              ? t("cases.noMatches") : t("cases.noneWaiting")}</p>}
            {data.items.map(row => {
              const customer = byId.get(row.org_id);
              return <article className={s.event} key={row.org_id + row.request_id}>
                {customer ? <>
                  <strong className={s.reference}>{customerLabel(customer)}</strong>
                  <div className="muted t-sm">
                    {t("cases.waitingSince")} · {fmtDateTime(row.waiting_since)}
                    {row.wait_minutes != null && <div className="num">{t("cases.elapsed", {
                      hours: fmtNumber(Math.floor(row.wait_minutes / 60)), minutes: fmtNumber(row.wait_minutes % 60),
                    })}</div>}
                  </div>
                  <bdi className={s.reference}>{row.request_id}</bdi>
                  <ReplyAssignment row={row} refreshing={receipts.isFetching} />
                  <div><Button size="sm" ref={returnTo?.id === row.org_id && returnTo.requestId === row.request_id ? target : undefined}
                    onClick={() => select({ ...customer, requestId: row.request_id })}>
                    {t("cases.view")}
                  </Button></div>
                </> : <p>{t("cases.missingCustomer")}</p>}
              </article>;
            })}
            <div className="row">
              {pages.length > 0 && <Button onClick={() => setPages(pages.slice(0, -1))}>{t("cases.previous")}</Button>}
              {data.after && <Button onClick={() => setPages([...pages, data.after!])}>{t("cases.next")}</Button>}
            </div>
          </>}</QueryState>
          {active.length > 0 && <SelectField label={t("tenants.support.selectOrg")} placeholder={t("tenants.support.pickOrg")}
            value={null} options={active.map(org => ({ id: org.id, label: customerLabel(org) }))}
            onChange={id => { const org = byId.get(id); if (org) select(org); }} />}
        </div>;
      }}</QueryState>
    </Composer>
  );
}

function Conversation({ org, onClose, change }: Props & { org?: Customer; change?: () => void }) {
  const [thread, setThread] = useState<string | undefined>(org?.requestId);
  const [creating, setCreating] = useState(false);
  const [category, setCategory] = useState<Category>("SUPPORT");
  const [message, setMessage] = useState("");
  const [resolving, setResolving] = useState(false);
  const [disposition, setDisposition] = useState<Draft["disposition"]>();
  const [revision, setRevision] = useState<number>();
  const [pages, setPages] = useState<string[]>([]);
  const [receipt, setReceipt] = useState<string>();
  const [redacting, setRedacting] = useState(false);
  const [reason, setReason] = useState<RedactionReason>();
  const history = useQuery({
    ...conversation(org?.id, thread, pages.at(-1)),
    gcTime: 0, enabled: !creating, refetchOnMount: "always",
  });
  const latest = thread && !pages.length && !history.isError ? history.data?.items[0] : undefined;
  const closed = latest?.action === "RESOLVE";
  const save = useCommand({
    run: (draft: Draft, key) => submit(org?.id, draft, key),
    verify: (draft, key) => verify(org?.id, draft, key),
    invalidates: [org ? queue : personal],
    forget: true,
    settle: true,
    onSuccess: result => {
      setMessage("");
      setRevision(undefined);
      setResolving(false);
      setDisposition(undefined);
      setReceipt(result.request_id);
      setCreating(false);
      setPages([]);
      setThread(result.request_id);
    },
  });
  const removal = useCommand({
    run: (request: string) => redact(org?.id, request, reason ?? "ERASURE_REQUEST"),
    invalidates: [org ? queue : personal],
    settle: true,
    onSuccess: () => { setRedacting(false); setReason(undefined); },
  });
  const busy = save.isPending || removal.isPending;
  const removable = !!thread && !pages.length && !!history.data?.items.some(event => !event.redacted);
  const canDecide = !!org && latest?.category === "FEATURE" && latest.disposition !== undefined;
  const dirty = message.length > 0 || disposition !== undefined;
  const stale = dirty && revision !== undefined && latest?.revision !== revision;
  const ready = !busy && !stale && (!disposition || canDecide) && !!message.trim() && (creating || (!!latest && !history.isFetching && (!org || !closed || !!disposition)));
  const send = (action: Draft["action"]) => {
    if (ready) save.mutate({ category: latest?.category ?? category, message: message.trim(), action, latest, disposition });
  };
  function open(requestId?: string) {
    setReceipt(undefined);
    setResolving(false);
    setDisposition(undefined);
    setRevision(undefined);
    setCreating(false);
    setPages([]);
    setThread(requestId);
    setRedacting(false);
    setReason(undefined);
    save.reset();
    removal.reset();
  }
  // A closed request stays closed to staff, except to record a later decision on a feature.
  const canCompose = creating || (latest && (!closed || !org || canDecide));
  const mode = redacting ? "remove" : creating ? "caseSubmit" : closed && !org ? "caseReopen" : resolving ? "caseResolve" : "caseReply";
  const respond = canCompose ? () => send(creating ? "OPEN" : closed ? org ? "RESOLVE" : "REOPEN" : resolving ? "RESOLVE" : "REPLY") : undefined;
  // Staff name a reason before the passkey prompt; a requester removes their own text.
  const removeText = () => {
    if (!thread || busy || (org && !reason)) return false;
    removal.mutate(thread);
  };
  return (
    <Composer open onClose={onClose} dirty={dirty} pending={save.isSending || removal.isSending} locked={save.isChecking || removal.isChecking}
      title={org ? t("cases.queue") : t("cases.title")} kicker={org?.name}
      consequence={redacting ? t("cases.redactConfirm") : org ? t("cases.vendorNote") : t("cases.disclosure")}
      notice={<><CommandError error={save.error} own={tooMany} /><CommandError error={removal.error} />
        {receipt && <div role="status">{t("cases.received")} <bdi>{receipt}</bdi></div>}</>}
      error={redacting ? removal.error : save.error}
      action={{ kind: "platformRequest", mode }}
      tone={redacting ? "danger" : undefined}
      incomplete={redacting ? busy || (!!org && !reason) : !ready}
      onSubmit={redacting ? removeText : respond}
      secondary={redacting ? <Button disabled={busy} onClick={() => { setRedacting(false); setReason(undefined); }}>{t("cases.keep")}</Button> : <>
        {change && <Button disabled={busy || dirty} onClick={change}>{t("cases.waiting")}</Button>}
        {(creating || thread) && <Button disabled={dirty || busy} onClick={() => open()}>{t("cases.list")}</Button>}
        {!org && !creating && !thread && <Button variant="primary" onClick={() => setCreating(true)}>{t("cases.create")}</Button>}
      </>}
    >
      <div className="form">
        {!creating && <>
          <div className="row">
            <Button size="sm" disabled={busy || history.isFetching} onClick={() => void history.refetch()}>{t("cases.refresh")}</Button>
            {thread && <bdi className={s.reference}>{thread}</bdi>}
            {removable && !redacting && <Button size="sm" disabled={busy || dirty} onClick={() => setRedacting(true)}>{t("cases.redact")}</Button>}
          </div>
          <QueryState q={history} compact>{data => <>
            {!data.items.length && <p>{thread ? t("cases.unavailable") : t("cases.empty")}</p>}
            {data.items.map(event => <article className={s.event} key={event.id}>
              <strong>{categoryName(event.category)} · {actionName(event.action)}</strong>
              <div className="muted t-sm">{event.vendor ? t("cases.vendor") : t("cases.sender")} · {fmtDateTime(event.created_at)}</div>
              <FeatureDecision event={event} latest={!thread || event.id === latest?.id} />
              {event.redacted ? <p className="muted">{t("cases.redacted")}</p> : <p dir="auto">{event.message}</p>}
              {!thread && <Button size="sm" onClick={() => open(event.request_id)}>{t("cases.view")}</Button>}
            </article>)}
            {(pages.length > 0 || data.before) && <div className="row">
              {pages.length > 0 && <Button disabled={busy || dirty} onClick={() => setPages(pages.slice(0, -1))}>{t("cases.newer")}</Button>}
              {data.before && <Button disabled={busy || dirty} onClick={() => setPages([...pages, data.before!])}>{t("cases.older")}</Button>}
            </div>}
          </>}</QueryState>
        </>}
        {creating && <Field required label={t("cases.category")}>{props =>
          <SelectInput {...props} disabled={busy} value={category} onChange={e => setCategory(e.target.value as Category)}>
            <option value="SUPPORT">{categoryName("SUPPORT")}</option>
            <option value="FEATURE">{categoryName("FEATURE")}</option>
          </SelectInput>}
        </Field>}
        {redacting && org && <Field required label={t("cases.redactReason")}>{props =>
          <SelectInput {...props} disabled={busy} value={reason ?? ""} onChange={e => setReason(e.target.value as RedactionReason)}>
            <option value="" disabled>{t("cases.redactReasonPick")}</option>
            <option value="ERASURE_REQUEST">{t("cases.redactReason.ERASURE_REQUEST")}</option>
            <option value="SHARED_IN_ERROR">{t("cases.redactReason.SHARED_IN_ERROR")}</option>
          </SelectInput>}
        </Field>}
        {latest && !closed && !redacting && <Field required label={t("cases.action")}>{props =>
          <SelectInput {...props} disabled={busy} value={resolving ? "RESOLVE" : "REPLY"} onChange={e => setResolving(e.target.value === "RESOLVE")}>
            <option value="REPLY">{t("cases.reply")}</option>
            <option value="RESOLVE">{t("cases.resolve")}</option>
          </SelectInput>}
        </Field>}
        {!redacting && (canDecide || disposition) && <DecisionField required={closed} value={disposition} disabled={busy} onChange={value => {
          if (!dirty) setRevision(latest?.revision);
          setDisposition(value);
          setReceipt(undefined);
        }} />}
        {stale && !redacting && <div role="alert">{t("cases.changed")}
          {latest && canCompose && <Button disabled={busy} onClick={() => setRevision(latest.revision)}>{t("cases.reviewed")}</Button>}
        </div>}
        {(canCompose || dirty) && !redacting && <Field label={t("cases.message")} required>{props =>
          <TextArea {...props} disabled={busy} value={message} onChange={e => {
              if (!dirty) setRevision(latest?.revision);
              setMessage(e.target.value);
              setReceipt(undefined);
            }}
            rows={5} maxLength={2000} placeholder={t("cases.placeholder")} />}
        </Field>}
      </div>
    </Composer>
  );
}
