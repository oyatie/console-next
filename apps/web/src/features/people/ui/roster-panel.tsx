// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, type RefObject } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { Building2 } from "lucide-react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate, fmtKrw } from "@console/i18n/format";
import { EMPLOYMENT_TYPE, LIFECYCLE_EVENT, label } from "../../../lib/labels";
import { QueryState } from "../../../lib/react/query-state";
import { useMountFocus } from "../../../ui/page/use-mount-focus";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { Kbd } from "../../../ui/record/record-section";
import { MenuButton, type MenuEntry } from "../../../ui/menu/menu-button";
import { employeeQuery } from "../api";
import type { RegisterItem } from "../domain/card";
import { daysBetween, offeredVerbs } from "../domain/roster";
import { retirementDate } from "../domain/employment";
import { EndActions } from "./end-actions";
import { useCardRegister } from "./use-card-register";
import { ExitPeek } from "./exit-peek";
import { StatusChip } from "./status-chip";
import { useCard } from "./use-card";
import { Avatar } from "../../../ui/avatar/avatar";
import { leaveDaysText } from "../../../lib/pure/leave-days";
import { Banner } from "../../../ui/banner/banner";
import s from "./roster.module.css";
import { plannedWhat, relDays } from "../present";

type Detail = components["schemas"]["EmployeeDetail"];

/**
 * The peek beside the roster (E1-peek): where the person sits, who, the next dated fact, the register items said as
 * present or missing (values masked: a peek never reveals), and the ways on: the record (Enter) and the actions the
 * server offers now. Read only; J/K follow the list, Esc closes.
 */
export function RosterPanel({ id, today, unitTriggerRef, onOpenUnit }: { id: string; today: string; unitTriggerRef?: RefObject<HTMLButtonElement | null>; onOpenUnit?: (unitId: string) => void }) {
  const detail = useQuery(employeeQuery(id));
  return <QueryState q={detail}>{(d) => <Peek d={d} today={today} unitTriggerRef={unitTriggerRef} onOpenUnit={onOpenUnit} />}</QueryState>;
}

function Peek({ d, today, unitTriggerRef, onOpenUnit }: { d: Detail; today: string; unitTriggerRef?: RefObject<HTMLButtonElement | null>; onOpenUnit?: (unitId: string) => void }) {
  const c = useCard(d);
  const heading = useRef<HTMLHeadingElement>(null);
  // The phone pane opens before an uncached record loads. Move focus off its temporary Back
  // control only while the user is still there; the identity stays visible through rotation.
  useMountFocus(d.employee.id, () => {
    const back = heading.current?.closest("aside")?.querySelector("[data-pane-back]");
    return back && back === document.activeElement ? heading.current : null;
  });
  const navigate = useNavigate();
  const e = d.employee;
  const place = [c.place.entity, ...(e.workplace_id ? [c.place.workplace, ...c.place.path] : [t("empCard.unplaced")])].filter(Boolean).join(" › ");
  const r = c.register.data;
  const { items, gaps, value } = useCardRegister(c);
  const verbs = offeredVerbs(d);
  const m = d.employment ?? d.pending_employment;
  const end = m?.contract_end_date ?? e.contract_end_date;
  const p = c.planned;
  const next = p ? { date: p.event_type === "TERMINATE" || p.event_type === "OFFBOARD" ? retirementDate(p.effective_date) : p.effective_date, what: plannedWhat(p, c.title) } : e.next_event && { date: e.next_event.event_type === "TERMINATE" ? retirementDate(e.next_event.effective_date) : e.next_event.effective_date, what: label(LIFECYCLE_EVENT, e.next_event.event_type) };
  const sub = [c.title(d.classification.grade_id) ?? e.position, d.employment?.employment_type && label(EMPLOYMENT_TYPE, d.employment.employment_type), e.hire_date && t("empCard.hired", { date: fmtDate(e.hire_date) })].filter(Boolean).join(" · ");
  // A peek shows what each register item holds without revealing: birth date and address show the server's mask.
  const shown = (i: RegisterItem) => (!i.present ? value(i) : i.key === "birth" ? c.facts.data?.birth_date ?? value(i) : i.key === "address" ? r?.address ?? value(i) : value(i));
  const acts: MenuEntry[] = verbs.map((v) => ({ id: v, text: t(`people.lifecycle.action.${v}`), label: t(`people.lifecycle.action.${v}`) }));
  return (
    <>
      {e.org_unit_id && onOpenUnit ? (
        <div>
          <Button ref={unitTriggerRef} size="sm" variant="ghost" onClick={() => onOpenUnit(e.org_unit_id!)}>
            <Building2 size={13} aria-hidden /> {place}
          </Button>
        </div>
      ) : (
        <div className={s.peekCrumb}><Building2 size={13} aria-hidden /> {place}</div>
      )}
      <div className={s.peekHead}>
        <Avatar name={e.name} />
        <div className="grow">
          <h2 ref={heading} data-pane-focus tabIndex={-1} className={s.peekName}>{e.name} <span className="code">{e.employee_number ?? t("people.number.none")}</span></h2>
          <span className={s.peekSub}>{sub}</span>
        </div>
        <StatusChip status={e.status} />
      </div>
      <div className="row">
        <Link className="btn btn--primary" to="/people/$id" params={{ id: e.id }}>{t("people.panel.open")} <Kbd k="Enter" /></Link>
        {acts.length > 0 && (
          // One act the server offers is one press; several sit behind the action menu as on the card.
          <nav aria-label={t("people.lifecycle.actions")}>
            {acts.length === 1
              ? <Link className="btn" to="/people/$id" params={{ id: e.id }} search={{ act: acts[0]!.id }}>{acts[0]!.text}</Link>
              : <MenuButton label={t("empCard.verb.act")} items={acts} onAction={(v) => void navigate({ to: "/people/$id", params: { id: e.id }, search: { act: v } })} />}
          </nav>
        )}
        {e.identity_review_required && <Chip tone="warn">{t("people.identityReview")}</Chip>}
      </div>
      {/* Keep record actions together so arriving register facts cannot move a visible control. */}
      <nav className="row" aria-label={t("crud.person.ends")}><EndActions id={e.id} /></nav>
      {e.status === "EXITED" && e.exit_date && <ExitPeek id={e.id} exitDate={e.exit_date} today={today} />}
      {next && (
        <Banner tone="warn" title={t("roster.peek.next", { days: daysBetween(today, next.date) })}>{t("empCard.next.what", { date: fmtDate(next.date), what: next.what })}</Banner>
      )}
      {/* Job, worksite, contract end, base pay and leave arrive with the person. */}
      <dl className={s.peekItems}>
        <div><dt className={s.peekTerm}>{t("people.field.jobPosition")}</dt><dd>{[e.job, e.position].filter(Boolean).join(" · ") || "—"}</dd></div>
        {e.worksite_name && <div><dt className={s.peekTerm}>{t("enum.importTarget.worksite_name")}</dt><dd>{e.worksite_name}</dd></div>}
        {end && <div><dt className={s.peekTerm}>{t("people.field.contractEnd")}</dt><dd className="num">{fmtDate(end)}{e.status !== "EXITED" && <> · {relDays(daysBetween(today, end))}</>}</dd></div>}
        <div><dt className={s.peekTerm}>{t("people.field.basePay")}</dt><dd className="num">{!m ? t("format.notComputable") : m.pay_withheld ? t("facts.pay.withheld") : m.base_pay === undefined ? t("people.field.restricted") : fmtKrw(m.base_pay)}</dd></div>
        {e.leave_remaining != null && <div><dt className={s.peekTerm}>{t("people.field.leave")}</dt><dd className="num">{t("people.field.leaveLeft", { days: leaveDaysText(e.leave_remaining) ?? e.leave_remaining })}</dd></div>}
      </dl>
      {c.manage && (
        <QueryState q={c.register}>{() => <section aria-labelledby="peek-register">
          <h3 id="peek-register" className={s.peekTitle}>
            {t("empCard.reg.title")}
            <span className={gaps ? s.peekGap : s.peekOk}>{gaps ? t("roster.peek.gaps", { count: gaps }) : t("roster.peek.whole")}</span>
          </h3>
          <dl className={s.peekItems}>
            {items.map((i) => (
              <div key={i.key}>
                <dt className={s.peekTerm}>{t("roster.peek.item", { no: i.no, item: t(`empCard.reg.item.${i.key}`) })}</dt>
                <dd>{shown(i)}</dd>
              </div>
            ))}
          </dl>
        </section>}</QueryState>
      )}
    </>
  );
}
