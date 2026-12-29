// SPDX-License-Identifier: LicenseRef-Proprietary
import { Fragment, useRef, useState, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";
import { Link } from "@tanstack/react-router";
import { isMessageId, t, type MessageId } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { APPROVAL_ROLE, INSURER, LIFECYCLE_EVENT, codeText, label } from "../../../lib/labels";
import { movedLeaveText } from "../../../lib/leave-text";
import { reasonLabel } from "../../../lib/reason-codes";
import { refusedText } from "../../../reference/org/domain/found";
import { domainText, periodText } from "../../../reference/periods/present";
import { isOwnAccount } from "../../../lib/react/handover";
import { OutcomeLink } from "../../../lib/react/outcome-link";
import { buttonClass } from "../../../ui/button/button-class";
import { DeadlineChip } from "../../../ui/deadline-chip/deadline-chip";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { Table, type Column } from "../../../ui/table";
import { useCardLayout } from "../../../ui/long-table/use-card-layout";
import { rowStep } from "../../../ui/long-table/row-keys";
import { DEADLINE_BUCKETS, deadlineBucket } from "../domain/deadline-bucket";
import type { AttentionInboxItem } from "../domain/inbox-filter";
import { groupedPeople } from "../domain/inline-decide";
import { peopleReviewSearch } from "../domain/people-review";
import { GrantNotice } from "./grant-notices";
import css from "./grouped-queue.module.css";

type InboxItem = AttentionInboxItem;
export type RowAction = (item: InboxItem, focusAfter?: string) => ReactNode;
type QueueColumn = Column<InboxItem> & { id: "task" | "subject" | "due" | "source" | "owner" | "actions" };
// oxlint-disable-next-line react/only-export-components -- Queue rows and their record share one presentation.
export const KIND_TEXT: Record<string, MessageId> = {
  lost_phone: "home.inbox.lostPhone",
  former_job_roles: "home.inbox.formerJobRoles",
  login_code_failed: "home.inbox.loginCodeFailed",
  account_binding_review: "people.account.bindingReview", leave_request: "home.part.leave", leave_other_days: "home.part.otherDays", leave_waiting: "home.part.leave", leave_answer_waiting: "home.part.leave",
  dispatch: "home.inbox.source.dispatch", support: "home.inbox.source.support", work: "home.inbox.source.workOrder", payroll: "accessCodes.domain.pay", governance: "home.inbox.source.governance",
  privacy_request: "home.inbox.privacyRequest",
  registration_check: "nts.title",
  identifier_correction_waiting: "entityRecord.corrections.title", identifier_correction_decide: "entityRecord.corrections.title", identifier_correction_apply: "entityRecord.corrections.title", identifier_correction_review: "entityRecord.corrections.title",
  access_move: "orgChangeAccess.title", setting_planned: "shell.link.settings", support_access: "home.part.support", approval: "home.attention.approvals", org_change: "home.part.changes", org_change_waiting: "home.part.changes", org_change_scheduled: "home.part.changes", org_change_approve: "home.part.decide",
  org_change_apply: "home.part.changes", org_change_draft: "home.part.changes", org_change_rejected: "home.part.changes", org_change_settle: "home.part.changes",
  hr_exit: "home.part.exits", hr_exit_confirm: "home.part.exits", hr_exit_confirm_hq: "home.part.exits", hr_exit_settle: "home.part.exits",
  hr_lifecycle: "home.part.failedActions", lifecycle_apply_failed: "home.part.failedActions", hr_request: "home.part.requests",
  register_review: "home.review.register", identity_review: "home.review.identity", unplaced: "home.review.unplaced",
  contract_renewal: "people.lifecycle.action.CONTRACT_RENEWAL", contract_pay: "facts.pay.undetermined", residence_ending: "home.part.residence", insurance_filing: "home.part.insurance", period_unlock: "home.part.unlocks", grant_notice: "access.grant.title", account_security: "account.second.title", ops_handover: "account.opsSecurity.designateTitle",
  payroll_sole_holder_review: "approvals.sole.reviewTitle", bank_account_sole_holder_review: "identifiers.bank.reviewTitle", leave_sole_holder_review: "approvals.sole.reviewLeave",
};
const VERB_TEXT: Record<string, MessageId> = {
  lost_phone: "home.inbox.open",
  former_job_roles: "home.inbox.open",
  login_code_failed: "home.inbox.open",
  account_binding_review: "home.inbox.open", leave_request: "home.inbox.open", leave_other_days: "home.inbox.open", leave_waiting: "home.inbox.open", leave_answer_waiting: "home.inbox.open",
  approval: "home.inbox.open", privacy_request: "home.inbox.open", org_change: "home.inbox.open", org_change_waiting: "home.inbox.open", org_change_scheduled: "home.inbox.open", hr_exit: "home.inbox.open", grant_notice: "home.inbox.open", account_security: "shell.account", ops_handover: "account.opsSecurity.designate",
  dispatch: "home.inbox.open", support: "home.inbox.open", work: "home.inbox.open", payroll: "home.inbox.open", governance: "home.inbox.open",
  registration_check: "nts.inbox.review",
  identifier_correction_waiting: "entityRecord.corrections.track", identifier_correction_decide: "home.inbox.correction.decide", identifier_correction_apply: "entityRecord.corrections.apply", identifier_correction_review: "entityRecord.corrections.review",
  setting_planned: "home.inbox.open", access_move: "composer.verb.assign", org_change_approve: "home.decide.review", org_change_apply: "org.change.effectuate", org_change_draft: "home.mine.edit",
  org_change_rejected: "home.mine.rejection", org_change_settle: "home.mine.settle",
  hr_exit_confirm: "exit.action.confirm_exit", hr_exit_confirm_hq: "exit.action.confirm_exit_hq", hr_exit_settle: "exit.action.prepare_settlement",
  lifecycle_apply_failed: "home.failed.review", hr_lifecycle: "home.failed.review", contract_renewal: "home.inbox.action.contract", contract_pay: "home.inbox.action.contractPay", residence_ending: "home.inbox.action.residence",
  insurance_filing: "statutory.open", identity_review: "home.failed.review", unplaced: "home.inbox.place", register_review: "home.inbox.action.register",
  support_access: "supportAccess.review", period_unlock: "periodLocks.request.review", hr_request: "home.requests.review",
  payroll_sole_holder_review: "periodLocks.review.acknowledge", bank_account_sole_holder_review: "periodLocks.review.acknowledge", leave_sole_holder_review: "periodLocks.review.acknowledge",
};
const REVIEW_LIST: Record<string, { review: string; status?: string } | null> = { unplaced: peopleReviewSearch("unplaced"), register_review: peopleReviewSearch("register"), identity_review: { review: "identity" }, lifecycle_apply_failed: { review: "failed", status: "all" } };
const REGISTER_FIELDS: Record<string, { label: MessageId; block: string }> = {
  birth: { label: "empCard.reg.item.birth", block: "s1" }, sex: { label: "empCard.reg.item.sex", block: "s1" }, address: { label: "empCard.reg.item.address", block: "s1" },
  job: { label: "empCard.reg.item.job", block: "s2" }, hire: { label: "empCard.reg.item.contract", block: "s3" }, contractEnd: { label: "empCard.reg.item.contract", block: "s3" }, career: { label: "empCard.reg.item.history", block: "s5" },
};

const RECORD_SOURCE: Record<string, MessageId> = {
  privacy_request: "account.privacy.title", approval_run: "home.attention.approvals",
  employee: "people.title", payroll_employee: "accessCodes.domain.pay", access_grants: "access.grant.title", user: "accounts.title", exit_case: "people.title", change_request: "home.part.requests",
  access_move: "orgChangeAccess.title", org_change: "home.part.changes", statutory: "statutory.title", account: "shell.account",
  setting: "shell.link.settings", access: "access.grant.title", account_access: "access.person.title", ops_holders: "account.opsSecurity.holders", period_lock: "home.part.unlocks", support_session: "home.part.support",
  identifier_correction: "entityRecord.corrections.title", registration_check: "nts.title", my_leave: "home.part.leave",
};

/** The anchor an entity's NTS card links its mismatch to (`/#nts-<check>`): the row's task carries it. */
// oxlint-disable-next-line react/only-export-components -- Both worklist tables give the row this anchor; the entry chunk stays without it.
export const ntsAnchor = (item: InboxItem) => item.kind === "registration_check" ? `nts-${item.id.split(":")[1]}` : undefined;

/** A setting's link: its key, and the scope it was changed at unless it holds for the whole company. */
const settingOf = (id = "") => { const [key = "", entity] = id.split("/"); return { key, entity }; };

// oxlint-disable-next-line react/only-export-components -- Queue rows and their record share one presentation.
export function taskTitleKey(item: InboxItem): MessageId {
  const kind = item.kind === "home_branch_review" ? "unplaced" : item.kind;
  if (item.context?.unlock?.exceptionId) return "periodLocks.review.title";
  if (kind === "period_unlock" && !item.context?.unlock) return "home.worklist.attendanceClose";
  const setting = kind === "setting_planned" && `settingsHub.key.${settingOf(item.links[0]?.id).key}`;
  if (setting && isMessageId(setting)) return setting;
  return KIND_TEXT[kind] ?? "home.inbox.unknown";
}

/** One deadline presentation for Home and the inbox route; membership and cursor order stay server-owned. */
// shortcut: server-paged rows; use LongTable when adding cross-page selection.
export function GroupedQueue({ items, action, extra, selected, onSelect, onOpen }: { items: InboxItem[]; action?: RowAction; extra?: RowAction; selected?: string; onSelect?: (id: string) => void; onOpen?: () => void }) {
  const surface = useRef<HTMLDivElement>(null);
  const compact = useCardLayout(surface, surface);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const normalized = items.map(item => item.kind === "home_branch_review" ? { ...item, kind: "unplaced" } : item).sort((a, b) => {
    if (!a.due || !b.due) return Number(!a.due) - Number(!b.due);
    return Date.parse(a.due) - Date.parse(b.due);
  });
  const folds = new Map<string, InboxItem[]>();
  for (const item of normalized) {
    const key = item.fold_key ? JSON.stringify([item.kind, item.fold_key, item.due ?? null]) : item.id;
    const siblings = folds.get(key) ?? [];
    siblings.push(item);
    folds.set(key, siblings);
  }
  const folded = new Map([...folds.values()].filter(rows => rows.length > 1).map(rows => [rows[0]!.id, rows]));
  const isFold = (item: InboxItem) => folded.get(item.id)?.[0] === item;
  const toggle = (id: string) => setExpanded(old => { const next = new Set(old); if (!next.delete(id)) next.add(id); return next; });
  const pick = onSelect && ((id: string) => { if (id === selected) onOpen?.(); else onSelect(id); });
  const rowId = (item: InboxItem) => isFold(item) ? `fold:${item.id}` : item.id;
  // A row's own command, then the controls every row may offer beside it (postponing it).
  const controls = new Map(normalized.map(item => {
    const own = recordAction(item, action), more = extra?.(item);
    return [item.id, own || more ? <>{own}{more}</> : null];
  }));
  const allColumns: QueueColumn[] = [
    { id: "task", header: t("home.inbox.column.task"), cell: item => {
      return <div role="presentation" onClick={e => { if (e.target instanceof Element && e.target.closest("a, button")) e.stopPropagation(); }} id={ntsAnchor(item)}>
      {isFold(item) ? <Button variant="ghost" aria-expanded={expanded.has(item.id)} onClick={e => { e.stopPropagation(); toggle(item.id); }}><ChevronRight size={16} aria-hidden data-expanded={expanded.has(item.id)} /><strong>{t("home.inbox.foldCount", { kind: t(taskTitleKey(item)), count: folded.get(item.id)!.length })}</strong></Button> : <strong>{t(taskTitleKey(item))}</strong>}
      {reasonLines(item).map(line => <div className="muted" key={line}>{line}</div>)}
      {(() => {
        const labels = [...new Set((item.context?.register?.missing_fields ?? []).flatMap(key => REGISTER_FIELDS[key] ? [REGISTER_FIELDS[key]!.label] : []))];
        return labels.length > 0 && <div className="row">{labels.map((id, i) => <Fragment key={id}>{i > 0 && " "}<Chip>{t(id)}</Chip></Fragment>)}</div>;
      })()}
      {item.context?.drafter && <div className="muted">{t("home.decide.drafter", { name: item.context.drafter })}</div>}
      {item.context?.command_id && <OutcomeLink id={item.context.command_id} />}
    </div>; } },
    { id: "subject", header: t("home.inbox.column.subject"), cell: item => <Subject item={item} /> },
    { id: "due", header: t("home.inbox.column.due"), width: "datetime", cell: item => item.due ? <>
      {item.days_remaining != null && <DeadlineChip days={item.days_remaining} severity={item.dueTone === "danger" ? "over" : item.dueTone === "warn" ? "due" : "far"} />}
      <div className={compact ? "sr-only" : "muted num"}>{fmtDateTime(item.due)}</div>
      {item.kind === "org_change_apply" && item.days_remaining != null && item.days_remaining <= 0 && <div className="muted num">{t("home.due.since", { days: -item.days_remaining })}</div>}
    </> : item.age_days != null ? <div className="muted num">{t("home.inbox.aging", { days: item.age_days })}</div> : null },
    { id: "source", header: t("home.inbox.column.source"), width: "code", cell: item => {
      const list = REVIEW_LIST[item.kind];
      if (list) return <Link to="/people" onClick={e => e.stopPropagation()} search={list}>{t(KIND_TEXT[item.kind]!)}</Link>;
      return t(RECORD_SOURCE[item.links[0]?.kind ?? ""] ?? "home.inbox.unknown");
    } },
    { id: "owner", header: t("home.inbox.column.owner"), width: "code", cell: item => item.kind.startsWith("org_change") ? label(APPROVAL_ROLE, item.who!) : item.who },
    { id: "actions", header: <span className="sr-only">{t("home.inbox.column.actions")}</span>, cell: item => {
      const control = isFold(item) ? null : controls.get(item.id);
      return control ? <div role="presentation" className={css.actions} onClick={e => e.stopPropagation()}>{control}</div> : null;
    } },
  ];
  const detail = (item: InboxItem) => isFold(item) && expanded.has(item.id) ? renderRows(folded.get(item.id)!.map(child => ({ ...child })), t(taskTitleKey(item))) : null;
  const renderRows = (rows: InboxItem[], name: string): ReactNode => {
    const columns = allColumns.filter(column => column.id === "due" ? rows.some(item => item.due || item.age_days != null) : column.id === "owner" ? rows.some(item => item.who) : column.id === "actions" ? rows.some(item => !isFold(item) && controls.get(item.id)) : true);
    return compact ? <div role={pick ? "grid" : "table"} aria-label={name} aria-colcount={columns.length}>
      <div role="rowgroup" className="sr-only"><div role="row">{columns.map((column, i) => <div role="columnheader" key={i}>{column.header}</div>)}</div></div>
      <div role="rowgroup">{rows.map(item => <Fragment key={item.id}>
        <div role="row" data-id={rowId(item)} data-row-id={rowId(item)} data-selected={selected === item.id && !isFold(item) || undefined} tabIndex={pick ? 0 : undefined} aria-selected={pick ? selected === item.id && !isFold(item) : undefined} onClick={pick && (() => pick(rowId(item)))} onKeyDown={pick && (e => { if (e.target === e.currentTarget && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); pick(rowId(item)); } })} className={css.phoneRow}>
          {columns.map((column, i) => <div role={pick ? "gridcell" : "cell"} aria-colindex={i + 1} data-column={column.id} data-type={column.type} key={i} className={column.id === "due" || column.id === "source" || column.id === "owner" ? "muted t-xs" : undefined}>{column.cell(item)}</div>)}
        </div>
        {isFold(item) && expanded.has(item.id) && <div role="row"><div role="cell" aria-colspan={columns.length}>{detail(item)}</div></div>}
      </Fragment>)}</div>
    </div>
    : <Table detail={detail} label={name} rows={rows} rowId={rowId} selected={selected} onSelect={pick} columns={columns} />;
  };
  return <div ref={surface} className={css.groups} onFocusCapture={e => { if (e.target.closest("a, button, input, select, textarea")) e.stopPropagation(); }} onKeyDownCapture={onSelect && (e => {
    if (!(e.target instanceof HTMLElement) || !e.target.matches("[data-id]")) return;
    const step = rowStep(e.nativeEvent);
    if (!step) return;
    const rows = [...surface.current!.querySelectorAll<HTMLElement>("[data-id]")].filter(row => row.getClientRects().length > 0);
    const next = rows[rows.indexOf(e.target) + step];
    if (next) { e.preventDefault(); e.stopPropagation(); next.focus(); next.scrollIntoView({ block: "nearest" }); }
  })}>{DEADLINE_BUCKETS.map(bucket => {
    const rows = [...folds.values()].map(siblings => siblings[0]!).filter(item => deadlineBucket(item) === bucket);
    if (!rows.length) return null;
    return <section key={bucket} aria-label={t(`home.inbox.bucket.${bucket}`)}>
      <h3>{t(`home.inbox.bucket.${bucket}`)}</h3>
      {bucket === "undated" && Object.entries(REVIEW_LIST).map(([kind, list]) => {
        const reviews = normalized.filter(item => item.kind === kind);
        if (!reviews.length) return null;
        const count = Math.max(reviews.length, ...reviews.map(item => item.context?.review_count ?? 0));
        return <div key={kind} className={css.reviewCount}><strong>{t("home.inbox.reviewCount", { kind: t(KIND_TEXT[kind]!), count })}</strong><Link to="/people" search={list ?? {}}>{t("home.inbox.viewAll")}</Link></div>;
      })}
      <div className={css.scroll}>{renderRows(rows, t(`home.inbox.bucket.${bucket}`))}</div>
    </section>;
  })}</div>;
}

export function Subject({ item }: { item: InboxItem }) {
  const { unlock, insurance, lifecycle, request, correction } = item.context ?? {};
  const subject = item.kind === "privacy_request" ? (item.context?.privacy_kinds ?? []).map(code => codeText(`account.privacy.kind.${code}`, t("enum.unknown"))).join(" · ") : unlock ? `${domainText(unlock.domain)} ${periodText(unlock)}` : request ? codeText(`requests.kind.${request.kind}`, t("requests.kind.OTHER")) : personOrPeople(item);
  const facts = correction ? [`${t("entityRecord.corrections.state")}: ${t(`entityRecord.corrections.status.${correction.status}`)}`, item.who && `${t("entityRecord.corrections.requester")}: ${item.who}`] : unlock ? [unlock.requester, unlock.reason_entry || isMessageId(`reason.period_unlock.${unlock.reason_code}`) ? reasonLabel("period_unlock", unlock.reason_code, unlock.reason_entry ?? undefined) : t("enum.unknown")]
    : insurance ? [label(INSURER, insurance.insurer), codeText(`statutory.${insurance.kind}`, t("home.inbox.unknown")), fmtDate(insurance.effective_date)]
    : lifecycle ? [label(LIFECYCLE_EVENT, lifecycle.action_kind), fmtDate(lifecycle.effective_date)]
    : request ? [codeText(`requests.reason.${request.reason_code}`, /^[A-Z][A-Z0-9_]*$/.test(request.reason_code) ? t("enum.unknown") : request.reason_code)] : [];
  return <>{subject}<div className="muted">{[...facts, item.ref, item.site, item.context?.worksite_name && `${t("import.target.worksite_name")}: ${item.context.worksite_name}`].filter(Boolean).join(" · ")}</div></>;
}

/** The person a review row names, or how many people the row stands for. */
// oxlint-disable-next-line react/only-export-components -- Queue rows and their record share one presentation.
export function personOrPeople(item: InboxItem): string {
  const people = groupedPeople(item);
  if (item.kind === "lost_phone" && !item.links.length) return t("home.inbox.atLeast", { count: item.context?.review_count ?? 0 });
  return people ? t("home.worklist.personCount", { count: people }) : item.title;
}

/** Only registered record kinds become links; source text cannot provide a URL. */
// oxlint-disable-next-line react/only-export-components -- Queue rows and their record share one presentation.
export function recordAction(item: InboxItem, action?: RowAction, textId?: MessageId, focusAfter?: string) {
  const link = item.links[0];
  if (!link) return null;
  const unlock = item.context?.unlock;
  const fields = (item.context?.register?.missing_fields ?? []).flatMap((key) => REGISTER_FIELDS[key] ? [REGISTER_FIELDS[key]!] : []);
  const defaultVerb = !unlock && item.kind === "period_unlock" ? "home.inbox.open" : VERB_TEXT[item.kind] ?? "home.inbox.open";
  const text = t(textId ?? defaultVerb, unlock ? { domain: domainText(unlock.domain), period: periodText(unlock) } : {});
  const className = buttonClass("secondary", { size: "sm" });
  const inline = action?.(item, focusAfter);
  const review = peopleReviewSearch(link.id);
  switch (link.kind) {
    case "privacy_request": return <Link to="/account/privacy/intake/$id" params={{ id: link.id }} className={className}>{text}</Link>;
    case "registration_check": {
      const [id, registrationId] = link.id.split("/");
      if (!id || !registrationId) return null;
      return <Link to="/org/entities/$id" params={{ id }} search={{ nts: registrationId }} className={className}>{text}</Link>;
    }
    case "identifier_correction": return <Link to="/org/entities" search={{ correction: link.id }} hash="identifier-corrections" className={className}>{text}</Link>;
    case "org_change": {
      // Where a due change failed, its page is the way on, not a look before the press.
      const failed = Boolean(item.context?.refused);
      return <>{inline}<Link to="/org/changes/$id" params={{ id: link.id }} className={buttonClass(inline && !failed ? "ghost" : "secondary", { size: "sm" })}>{failed ? t("home.inbox.open") : inline && item.kind === "org_change_apply" ? t("home.decide.review") : text}</Link></>;
    }
    case "people_review": return review && <Link to="/people" search={review} className={className}>{text}</Link>;
    case "employee": return <Link to="/people/$id" params={{ id: link.id }} search={item.kind === "lost_phone" ? { tab: "access" } : item.kind === "contract_renewal" ? { act: "CONTRACT_RENEWAL" } : item.kind === "unplaced" ? { act: "TRANSFER" } : {}} hash={item.kind === "register_review" ? fields[0]?.block ?? "register" : item.kind === "contract_pay" ? "s3" : item.kind === "residence_ending" ? "s1" : undefined} className={className}>{text}</Link>;
    case "payroll_employee": return <Link to="/payroll/employees/$employeeId" params={{ employeeId: link.id }} search={{ period: undefined, pay_date: undefined }} className={className}>{text}</Link>;
    case "access_grants": return <Link to="/access/grants" search={{}} className={className}>{t("access.grant.title")}</Link>;
    case "user": return <Link to="/people" search={{ view: "accounts", sel: link.id }} className={className}>{text}</Link>;
    case "account_access": return <Link to="/access/people/$accountId" params={{ accountId: link.id }} className={className}>{text}</Link>;
    case "support_session": return <Link to="/audit/support-access" search={{ review: link.id }} className={className}>{text}</Link>;
    case "change_request": return <Link to="/people/requests" search={{ sel: link.id }} className={className}>{text}</Link>;
    case "exit_case": return <Link to="/people/exits/$id" params={{ id: link.id }} search={{ act: item.kind === "hr_exit_confirm" ? "confirm_exit" : item.kind === "hr_exit_confirm_hq" ? "confirm_exit_hq" : "prepare_settlement" }} className={className}>{text}</Link>;
    case "period_lock": return unlock?.exceptionId ? inline : <Link to="/people/period-locks" search={{ review: link.id }} className={className}>{text}</Link>;
    // A leave request opens its approval document, where it is decided; other workflow runs have no page to open here.
    case "approval_run": return item.kind === "leave_request" || item.kind === "leave_answer_waiting" ? <Link to="/approvals/$approvalId" params={{ approvalId: link.id }} className={className}>{text}</Link> : null;
    case "my_leave": return <Link to="/leave" className={className}>{text}</Link>;
    case "pay_run": return <Link to="/payroll/runs/$id" params={{ id: link.id }} className={className}>{text}</Link>;
    case "account": return <>{inline}<Link to="/account" className={buttonClass("ghost")}>{t(textId ?? "shell.account")}</Link></>;
    case "access_move": return inline;
    case "setting": return <Link to="/settings" search={settingOf(link.id)} className={className}>{text}</Link>;
    // Only a holder can name the next one; whoever administers access here takes the roles off whom they want named.
    case "ops_holders": return isOwnAccount(link.id)
      ? <Link to="/account" hash="account-ops-security" className={className}>{text}</Link>
      : <Link to="/access" className={className}>{t("home.inbox.open")}</Link>;
    case "access": return <GrantNotice id={link.id} role={item.title} entries={item.context?.grants ?? []} />;
    case "statutory": return <Link to="/statutory" search={{ event: link.id }} className={className}>{text}</Link>;
    default: return null;
  }
}

// oxlint-disable-next-line react/only-export-components -- Queue rows and their record share one presentation.
export function reasonLines(item: InboxItem) {
  const refused = item.context?.refused;
  if (refused) return [t("orgChange.status.refused"), refusedText({ reasonCode: refused.reason_code ?? undefined })].filter(Boolean);
  const isAttendanceClose = item.kind === "period_unlock" && !item.context?.unlock;
  const contextReason = item.kind.startsWith("org_change") ? undefined : item.context?.leave ? movedLeaveText(item.context.leave) : item.context?.reason?.trim();
  const reason =
    item.context?.unlock?.exceptionId || isAttendanceClose
      ? ""
      : item.kind === "account_security"
        ? t(item.context?.is_ops ? "account.second.whyOps" : "account.second.why")
        : REVIEW_LIST[item.kind] || (item.kind === "contract_renewal" && !item.due)
          ? ""
          : codeText(`home.inbox.reason.${item.kind}`, "");
  return [...new Set([reason, contextReason])]
    .filter((line): line is string => !!line && line !== item.title && line !== t(taskTitleKey(item)));
}
