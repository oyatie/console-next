// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState } from "react";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { getRouteApi } from "@tanstack/react-router";
import { User } from "lucide-react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { Chip } from "../../../ui/chip";
import { todayKst } from "../../../lib/pure/today";
import { Button } from "../../../ui/button/button";
import { DateField } from "../../../ui/date/date-field";
import { retirementDate } from "../domain/employment";
import { LIFECYCLE_EVENT, label } from "../../../lib/labels";
import { Field } from "../../../ui/field/field";
import { TextArea } from "../../../ui/field/text-area";
import { Banner } from "../../../ui/banner/banner";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { ReasonCodeField } from "../../../reference/reason/ui/reason-code-field";
import { reasonCodesQuery, reasonLabel, useExitClass } from "../../../lib/reason-codes";
import { useDraft } from "../../../lib/react/use-draft";
import { QueryState } from "../../../lib/react/query-state";
import { eventsQuery, exitGuardsQuery, reportExit } from "../api";
import type { ExitPerson } from "./exit-block";
import { OpsExitNote } from "./ops-exit-note";
import { StepFrame } from "./exit-foot";
import { ExitPreflight } from "./legal-preflight";
import { useTrailPreview } from "./lifecycle-trail-preview";
import { focusFirstInvalid, useExitCommand } from "./use-exit-command";
import s from "./exit.module.css";

const route = getRouteApi("/app/people/$id");
const NOTE_MAX = 1000;

/**
 * Reporting an exit opens its case (spec E5-exit); nothing about the employee changes until HR confirms. The last
 * working day has no default (it decides the outcome): a contract worker's contract end is offered as a chip, else it
 * is typed. What must be settled first is named above it: a reservation dated after that day would apply to someone
 * who has left. The exit reason is recorded once the exit is in effect (backend-followups EMP-UI 14).
 */
export function ReportForm({ employee, contractEnd = false, onClose, onDone }: { employee: ExitPerson; contractEnd?: boolean; onClose: () => void; onDone: (message: string, reference?: string) => void }) {
  const today = todayKst();
  const reasons = useQuery(reasonCodesQuery("exit_reason"));
  const draft = useDraft({
    route: "/people/$id", record: employee.id, form: contractEnd ? "exit.contract_end" : "exit.report",
    initial: { date: contractEnd ? employee.contract_end_date ?? "" : "", note: "", reason: contractEnd ? "CONTRACT_END" : null as string | null },
    text: (v) => `${t("exit.report")} · ${employee.name}\n${t("exit.field.date")}: ${v.date}\n${t("exit.field.reason")}: ${v.reason ? reasonLabel("exit_reason", v.reason, reasons.data?.items.find((r) => r.code === v.reason)) : ""}\n${t("exit.field.circumstances")}: ${v.note}`,
  });
  const { date, note, reason } = draft.value;
  const preview = useTrailPreview(["EXIT"], { exit_reason: reason ?? undefined, effective_date: date || undefined });
  const reasonsRead = !reasons.isPending;
  const exitClass = useExitClass(reason);
  const guards = useQuery({ ...exitGuardsQuery(employee.id, date, reason), enabled: Boolean(date), placeholderData: keepPreviousData });
  const [tried, setTried] = useState(false);
  const formId = useId();
  const navigate = route.useNavigate();
  const run = useExitCommand({
    check: "resend",
    run: (_: void, key: string) => reportExit({ employee_id: employee.id, effective_exit_date: date, site_manager_note: note.trim(), exit_reason_code: reason ?? undefined }, key),
    onSuccess: (out) => { draft.discard(); onDone(t("exit.reported", { name: employee.name }), out.id); },
  });
  const problems = { date: !date, note: !note.trim() };
  const missing = Object.values(problems).filter(Boolean).length;
  const when = date ? fmtDate(date) : "";
  // The history is the directory's: without it nothing is named here, and the exit can't be confirmed before what is
  // reserved after the last working day is withdrawn.
  const access = useQuery(myAccessQuery).data;
  const history = access !== undefined && accessRefusal(access, { domain: "hr_basic", level: "view" }) === null;
  const later = (useQuery({ ...eventsQuery(employee.id), enabled: history }).data?.items ?? []).filter((x) => x.state === "SCHEDULED" && (!date || x.effective_date > date));
  return (
    <StepFrame
      sections={preview}
      formId={formId}
      onSubmit={() => {
        setTried(true);
        if (missing === 0) run.submit(undefined);
        else focusFirstInvalid(formId);
      }}
      sheet={{
        kicker: <><User size={12} aria-hidden />{t("lifecycle.kicker", { name: employee.name, number: employee.employee_number ?? "—", where: [employee.org_unit, employee.position].filter(Boolean).join(" · ") })}</>,
        title: t("exit.report"),
        onClose,
      }}
      run={run}
      loading={reasons.isPending}
      employeeId={employee.id}
      consequence={date ? t("exit.report.consequence.dated", { name: employee.name, date: when }) : t("exit.report.consequence", { name: employee.name })}
      note={draft.problem || draft.restored ? <output>{t(draft.problem ? "draft.unavailable" : "draft.restored")}</output> : undefined}
      missing={tried ? missing : 0}
      aside={draft.restored && !draft.problem && <Button variant="ghost" onClick={draft.discard} disabled={run.pending}>{t("draft.discard")}</Button>}
      action={{ kind: "exitReport", mode: "apply", count: 1 }}
    >
      <OpsExitNote employeeId={employee.id} search={employee.employee_number || employee.name} />
      <fieldset className={s.group} disabled={run.locked}>
        <DateField
          label={t("exit.field.date")}
          required
          today={today}
          presets={employee.contract_end_date ? [{ label: t("exit.field.date.contractEnd"), date: employee.contract_end_date }] : []}
          value={date}
          onChange={(nextDate) => draft.set({ ...draft.value, date: nextDate })}
          showErrors={tried}
          // Decision #9: the field is the last working day; the statutory exit date and the insurance loss date are the day after.
          echo={`${t("exit.field.date.statutory")} ${fmtDate(retirementDate(date || today))} · ${t("exit.field.date.loss")} ${fmtDate(retirementDate(date || today))}`}
          error={tried && problems.date ? t("exit.error.date") : undefined}
        />
        {/* What to settle first sits under the date it depends on: drawn above it, it pushed the field being typed in down. */}
        {access !== undefined && !history && <Banner tone="info" title={t("exit.report.reserved")} />}
        {later.length > 0 && (
          <Banner tone="warn" live="polite" title={t("exit.report.first", { n: later.length })}>
            <ul className={s.lines}>
              {later.map((x) => (
                <li key={x.id} className={s.firstRow}>
                  <span>{t("exit.report.firstItem", { date: fmtDate(x.effective_date), action: label(LIFECYCLE_EVENT, x.event_type) })}</span>
                  {/* The withdrawal opens over the record and its receipt comes back to this report. */}
                  <Button variant="ghost" onClick={() => void navigate({ search: { act: `cancel:${x.id}`, back: "exit.report" } })}>{t("exit.report.cancelFirst")}</Button>
                </li>
              ))}
            </ul>
            <span>{t("exit.report.firstHint")}</span>
          </Banner>
        )}
        {/* The one exit reason list (BW-07 exit_reason; the case's code is the register's reason). Optional: unknown now, it is
            recorded on the card after the exit. */}
        {/* Drawn once the list has landed, with the field under it: twenty chips arriving late pushed it down. */}
        {reasonsRead && <ReasonCodeField domain="exit_reason" look="chips" required={false} label={t("exit.field.reason")} value={reason} onChange={(nextReason) => draft.set({ ...draft.value, reason: nextReason })} hint={t("exit.field.reason.hint")} />}
        {reasonsRead && <Field
          label={t("exit.field.circumstances")}
          hint={t("exit.field.count", { count: note.length, max: NOTE_MAX })}
          required
          error={tried && problems.note ? t("exit.error.text") : undefined}
        >
          {(p) => <TextArea {...p} maxLength={NOTE_MAX} value={note} onChange={(e) => draft.set({ ...draft.value, note: e.target.value })} />}
        </Field>}
        {exitClass?.involuntary && <Chip tone="warn">{t("exit.class.involuntary")}</Chip>}
        {date && <QueryState q={guards}>{(facts) => <ExitPreflight facts={facts} involuntary={Boolean(exitClass?.involuntary)} />}</QueryState>}
      </fieldset>
    </StepFrame>
  );
}
