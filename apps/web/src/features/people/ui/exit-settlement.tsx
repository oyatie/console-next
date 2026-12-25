// SPDX-License-Identifier: LicenseRef-Proprietary
import { retirementDate } from "../domain/employment";
import { useId, useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { DateField } from "../../../ui/date/date-field";
import { Field } from "../../../ui/field/field";
import { wholeOf, wholeProblem, wholeText } from "../../../ui/number-field/whole-amount";
import { WholeInput } from "../../../ui/number-field/whole-input";
import { CommandError } from "../../../lib/react/command-error";
import { useCommand } from "../../../lib/react/command";
import { useSettled } from "../../../lib/react/settled";
import { todayKst } from "../../../lib/pure/today";
import { draftExitApproval, mySub, problemOf } from "../api";
import type { Effect } from "../domain/exits";
import { ineligibleSeverance, settlementOutcome } from "../domain/severance";
import { SettlementFigures } from "./exit-facts";
import { NoticePayFact } from "./exit-notice-pay";
import { StepFrame, type SheetSpec } from "./exit-foot";
import { EXIT_INVALIDATES, focusFirstInvalid, useExitCommand } from "./use-exit-command";
import s from "./exit.module.css";

type Case = components["schemas"]["EmployeeExitCase"];
type Input = components["schemas"]["ExitSettlementInput"];
type Fields = { start: string; end: string; days: string; total: string; ordinary: string };
/** Which input feeds each server source field (missing_source_fields names them). */
const SOURCE: Record<keyof Fields, keyof Input> = {
  start: "average_wage_period_start",
  end: "average_wage_period_end",
  days: "average_wage_calendar_days",
  total: "average_wage_total_won",
  ordinary: "monthly_ordinary_wage_won",
};
const KEYS = Object.keys(SOURCE) as (keyof Fields)[];
const shown = (k: keyof Fields, v: string) => (!v ? t("uiConflict.empty") : k === "start" || k === "end" ? fmtDate(v) : wholeText(v));
/** An amount typed another way ("9,200,000.00") is still the same one. */
const alike = (a: string, b: string) => a === b || (wholeOf(a) !== null && wholeOf(a) === wholeOf(b));

/**
 * Wage sources for the statutory severance calculation. Saving the draft has the server compute the figures
 * (no client arithmetic); submitting sends no input, so the server files exactly the package on screen.
 * Both name that package: one that somebody else computed since is neither replaced nor filed unread.
 * Submission waits, with its reason beside it, until the figures shown match the form and the exit is in effect.
 */
export function SettlementForm({ c, aside, sheet, stale, follow, onDone }: {
  c: Case;
  aside?: ReactNode;
  sheet?: SheetSpec;
  stale?: Effect | null;
  follow?: ReactNode;
  onDone: (message: string, reference?: string) => void;
}) {
  const p = c.settlement_package;
  const ineligible = ineligibleSeverance(p);
  const outcome = settlementOutcome(p);
  const stored: Fields = {
    start: p?.average_wage_period_start ?? "",
    end: p?.average_wage_period_end ?? "",
    days: p?.average_wage_calendar_days?.toString() ?? "",
    total: p?.average_wage_total_won?.toString() ?? "",
    ordinary: p?.monthly_ordinary_wage_won?.toString() ?? "",
  };
  const [f, setF] = useState(stored);
  // Wages somebody else saved since replace the ones shown. Once something was typed, both stand side by side and one
  // press takes one or the other, whole: a period and its total belong together.
  const [base, setBase] = useState(stored);
  const take = (theirs: boolean) => {
    setBase(stored);
    if (theirs) setF(stored);
  };
  const moved = KEYS.some((k) => stored[k] !== base[k]);
  const conflicts = moved && KEYS.some((k) => !alike(f[k], base[k])) ? KEYS.filter((k) => !alike(f[k], stored[k])) : [];
  if (moved && !conflicts.length) take(true);
  const [opened] = useState(p?.generated_at);
  const at = p ? fmtDateTime(p.generated_at) : "";
  const changed = p?.generated_by && p.generated_by !== mySub() && p.generated_at !== opened;
  const settled = useSettled(p?.generated_at);
  const [tried, setTried] = useState(false);
  const formId = useId();
  const name = c.employee_name;
  const set = (k: keyof Fields) => (v: string) => setF((x) => ({ ...x, [k]: v }));
  const input: Input = {
    average_wage_period_start: f.start,
    average_wage_period_end: f.end,
    average_wage_calendar_days: wholeOf(f.days)!,
    average_wage_total_won: wholeOf(f.total)!,
    monthly_ordinary_wage_won: wholeOf(f.ordinary)!,
  };
  // A saved draft keeps the form open: the refreshed package brings its figures here for review. It also answers
  // a submit refused because the figures' inputs changed, or were not kept, after they were computed. A
  // not-eligible package computed again may now need wage figures: the case comes back asking for them.
  const save = useCommand({
    run: () => draftExitApproval(c.id, { submit: false, expected_generated_at: p?.generated_at, ...(ineligible ? {} : { settlement_input: input }) }),
    invalidates: EXIT_INVALIDATES,
    settle: true,
    onSuccess: () => submit.reset(),
    announce: (out) => t(out.settlement_package?.missing_source_fields.length ? "exit.settlement.needsSources" : "exit.settlement.drafted", { name }),
  });
  const submit = useExitCommand({
    caseId: c.id,
    check: "submit",
    run: () => draftExitApproval(c.id, { submit: true, expected_generated_at: p?.generated_at }),
    onSuccess: () => onDone(t("exit.settlement.submitted", { name }), c.id),
  });
  // Submit refused because these figures' inputs changed, or were not kept, after they were computed: they are
  // not shown as current, and saving computes them again.
  const refusal = problemOf(submit.error)?.code;
  const unverified = refusal === "settlement_inputs_unverified";
  const outdated = unverified || refusal === "settlement_inputs_changed";
  const same = !outdated && (Boolean(ineligible) || KEYS.every((k) => alike(f[k], stored[k])));
  const computed = p && (ineligible || ((outcome === undefined || outcome === "ELIGIBLE") && p.severance_pay_won != null)) && p.missing_source_fields.length === 0;
  const why =
    conflicts.length ? t("exit.settlement.why.choose")
    : !computed ? t("exit.settlement.why.notComputed")
    : !same ? t(unverified ? "exit.settlement.why.unverified" : outdated ? "exit.settlement.why.outdated" : "exit.settlement.why.changed")
    : c.exit_event_state === "SCHEDULED" ? t("exit.settlement.why.scheduled", { date: fmtDate(retirementDate(c.effective_exit_date)) })
    : c.exit_event_state === "APPLY_FAILED" ? t("exit.settlement.why.failed")
    : null;
  const sourceLabels: Record<string, string> = {
    average_wage_period_start: t("exit.settlement.periodStart"),
    average_wage_period_end: t("exit.settlement.periodEnd"),
    average_wage_calendar_days: t("exit.settlement.calendarDays"),
    average_wage_total_won: t("exit.settlement.totalWage"),
    monthly_ordinary_wage_won: t("exit.settlement.ordinaryWage"),
    pre_exit_three_month_wage_sources: t("exit.settlement.sources.threeMonths"),
  };
  const unread = (k: keyof Fields) => (k === "start" || k === "end" ? undefined : wholeProblem(f[k]));
  const empty = ineligible ? [] : KEYS.filter((k) => !f[k] || unread(k));
  // The server's missing-source list marks a field only once a draft was saved with figures: on a fresh form
  // every field is empty and nothing has been tried, so nothing is shown as wrong yet.
  const saved = KEYS.some((k) => stored[k]);
  const error = (k: keyof Fields) =>
    tried && !f[k] ? t("exit.error.text") : tried && unread(k) ? unread(k) : saved && same && p?.missing_source_fields.includes(SOURCE[k]) ? t("exit.settlement.missing") : undefined;
  const locked = save.isPending || submit.locked || Boolean(stale);
  const date = (k: "start" | "end", label: string) => (
    <DateField label={label} required value={f[k]} onChange={set(k)} today={todayKst()} error={tried && !f[k] ? t("exit.error.text") : undefined} />
  );
  const amount = (k: "total" | "ordinary", label: string) => (
    <Field label={label} required unit={t("exit.settlement.unit.won")} error={error(k)}>
      {(ctl) => <WholeInput {...ctl} value={f[k]} onValue={set(k)} />}
    </Field>
  );
  return (
    <StepFrame
      formId={formId}
      onSubmit={() => submit.submit(undefined)}
      sheet={sheet}
      run={submit}
      busy={save.isPending || !settled}
      stale={stale}
      follow={follow}
      employeeId={c.employee_id}
      consequence={t(ineligible ? "exit.settlement.notEligible.consequence" : "exit.settlement.consequence", { name })}
      missing={tried ? empty.length : 0}
      aside={aside}
      action={{ kind: "settlement", mode: "request", count: 1 }}
      tone="danger"
      blocked={why ? { reason: why } : undefined}
      draftTone={computed && same ? "secondary" : "primary"}
      draftAction={{ kind: "settlement", mode: "calculate", count: 1 }}
      onSaveDraft={() => {
        // Only wage figures can be wrong: a not-eligible form sends none, and may come back asking for them.
        if (!ineligible) setTried(true);
        if (conflicts.length) document.getElementById(`${formId}-theirs`)?.focus();
        else if (empty.length === 0) save.mutate(undefined);
        else focusFirstInvalid(formId);
      }}

    >
      {Boolean(p?.missing_source_fields.length) && <section className={s.blocking} aria-label={t("exit.settlement.sources.title")}>
        <h3 className={s.groupTitle}>{t("exit.settlement.sources.title")}</h3>
        <ul className={s.lines}>
          {p?.missing_source_fields.map(source => <li key={source}>
            {source === "hire_date" ? <Link to="/people/$id" params={{ id: c.employee_id }} search={{ act: "fix:hire_date" }} className={buttonClass("ghost", { size: "sm" })}>{t("exit.settlement.sources.hire")}</Link>
              : source === "statutory_rules" ? t("exit.settlement.sources.rules")
              : <>{sourceLabels[source] ?? source} · {t("exit.settlement.sources.enter")}</>}
          </li>)}
        </ul>
      </section>}
      {p && (conflicts.length > 0 || changed) && <section className={s.blocking} role="status">
        <h3 className={s.groupTitle}>{p.generated_by_name ? t("uiConflict.changedBy", { actor: p.generated_by_name, at }) : t("uiConflict.changedBy.hidden", { at })}</h3>
        {conflicts.length > 0 && <>
          <ul className={s.lines}>
            {conflicts.map((k) => <li key={k}>{sourceLabels[SOURCE[k]]} · {t("uiConflict.mine")} {shown(k, f[k])} · {t("uiConflict.current")} {shown(k, stored[k])}</li>)}
          </ul>
          <div className="row">
            <Button id={`${formId}-theirs`} onClick={() => take(true)}>{t("uiConflict.useTheirs")}</Button>
            <Button onClick={() => take(false)}>{t("uiConflict.keepMine")}</Button>
          </div>
        </>}
      </section>}
      {!ineligible && <fieldset className={s.group} disabled={locked}>
        <legend className={s.groupTitle}>{t("exit.settlement.period")}</legend>
        <div className={s.pair}>
          {date("start", t("exit.settlement.periodStart"))}
          {date("end", t("exit.settlement.periodEnd"))}
        </div>
        <Field label={t("exit.settlement.calendarDays")} required unit={t("exit.settlement.unit.days")}  error={error("days")}>
          {(ctl) => <WholeInput {...ctl} value={f.days} onValue={set("days")} />}
        </Field>
        <div className={s.pair}>
          {amount("total", t("exit.settlement.totalWage"))}
          {amount("ordinary", t("exit.settlement.ordinaryWage"))}
        </div>
      </fieldset>}
      {p && same && <SettlementFigures pkg={p} />}
      {c.notice_pay && <NoticePayFact pay={c.notice_pay} disposition={c.notice_disposition} dailyWageBasis={c.settlement_package?.daily_wage_basis} />}
      <CommandError error={conflicts.length ? null : save.error} />
    </StepFrame>
  );
}
