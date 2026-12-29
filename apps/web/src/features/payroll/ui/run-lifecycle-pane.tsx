// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { useSettled } from "../../../lib/react/settled";
import { useSteadyRows } from "../../../lib/react/steady-rows";
import { Banner } from "../../../ui/banner/banner";
import { Check } from "../../../ui/button/button";
import { Button } from "../../../ui/button/button-base";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { Composer } from "../../../ui/composer/composer";
import { Field } from "../../../ui/field/field";
import { KeyValue } from "../../../ui/key-value/key-value";
import { TextArea } from "../../../ui/field/text-area";
import { Pager } from "../../../ui/pager";
import {
  payrollClosePreflightQuery,
  payrollExceptionsQuery,
  resolvePayrollException,
  resolvePayrollExceptions,
  type PayrollException,
} from "../api";
import { isStaleVersion, payrollLifecycleError, preflightLabel, refusedSource } from "../present";
import type { PayrollRunDetail } from "../domain/run-register";
import { AnswerSelected } from "./answer-selected";
import { CarriedPay, ExceptionAbout, ExceptionSummary } from "./exception-about";
import { PensionQuestion } from "./pension-wish";
import { PreflightFinding } from "./preflight-finding";
import { DayLinks } from "./day-links";
import { RunDeliveryPane } from "./run-delivery-pane";
import { LockRunPeriod } from "./run-period-lock";
import { UninsuredAnswer } from "./uninsured-answer";
import s from "./payroll-console.module.css";

export type RunSideTab = "preflight" | "exceptions" | "delivery";

/** People answered together are on one page. */
const QUESTIONS = 200;
const about = (exc: PayrollException) => JSON.stringify(exc.detail);
const withheld = (exc: PayrollException) => Boolean(exc.detail.attendance_holds?.length || exc.detail.declared_holds?.length);
/** An open question that a correction has to come before. */
const awaitsCorrection = (exc: PayrollException) => withheld(exc) && !exc.carried_from_run_id;
/** A question the server takes neither answer to before a new pay source. */
const awaitsSource = (exc: PayrollException) => exc.status === "OPEN" && Boolean(exc.detail.requires_itemization) && !withheld(exc) && !exc.carried_from_run_id;

/** What a hold pays now, and first how to leave unapproved hours out. Hours that are withheld aren't in what was calculated. */
const holdEffect = ({ detail }: PayrollException) => detail.attendance_holds?.length || detail.declared_holds?.length ? undefined
  : <div>{[detail.overtime_open_minutes && t("payrollRun.exceptions.holdLeaveOut"), t("payrollRun.exceptions.holdPays")].filter(Boolean).join(" ")}</div>;

export function RunLifecyclePane({
  tab,
  detail,
  onFind,
}: {
  tab: RunSideTab;
  detail: PayrollRunDetail;
  /** Shows a person's line in the register, by name. */
  onFind?: (name: string) => void;
}) {
  const [offset, setOffset] = useState(0);
  const preflight = useQuery({
    ...payrollClosePreflightQuery(detail.run.id),
    enabled: tab === "preflight",
  });
  const exceptions = useQuery({
    ...payrollExceptionsQuery(detail.run.id, { offset, limit: QUESTIONS }),
    enabled: tab === "exceptions",
  });
  const shown = exceptions.data?.decision_version;
  // The hold form keeps the version it opened over until a refusal says the run was calculated again.
  const [holdTarget, setHoldTarget] = useState<{ exception: PayrollException; opened?: typeof shown } | null>(null);
  const [holdReason, setHoldReason] = useState("");
  // What each ticked question was about, and the run the first tick was made on: a press answers those and no later ones.
  const [ticks, setTicks] = useState<{ at?: typeof shown; about: Readonly<Record<string, string>> }>({ about: {} });
  // Whose reason of last year another one is picked for: the press that keeps them leaves these out.
  const [picked, setPicked] = useState<Readonly<Record<string, boolean>>>({});
  const deciding = holdTarget?.opened ?? shown;
  const settled = useSettled(deciding);
  const questions = useSteadyRows(tab === "exceptions" && exceptions.data ? `${offset}:${shown}` : null, exceptions.data?.items ?? []);
  // Several people's questions of one kind take one answer.
  const open = questions.rows.filter(exc => exc.status === "OPEN");
  const unapproved = open.filter(exc => exc.detail.overtime_open_minutes);
  // The server takes no confirmation of these before a correction or a new pay source.
  const apart = unapproved.filter(exc => exc.detail.requires_itemization || exc.detail.attendance_holds?.length || exc.detail.declared_holds?.length);
  const kinds = ([
    { label: "payrollRun.exceptions.selectUnapproved", apart, rows: unapproved.filter(exc => !apart.includes(exc)) },
    { label: "payrollRun.exceptions.selectUnrecorded", rows: open.filter(exc => exc.detail.uncounted_days?.length) },
    { label: "payrollRun.exceptions.selectHoursChanged", rows: open.filter(exc => exc.detail.hours_changed) },
    { label: "payrollRun.exceptions.selectBirthDateMissing", under60: true, rows: open.filter(exc => exc.detail.birth_date_missing) },
    { label: "payrollRun.exceptions.selectAfter60", after60: true, rows: open.filter(exc => exc.detail.continues_won != null && exc.employee_id) },
    { label: "payrollRun.exceptions.selectUninsured", uninsured: true, rows: open.filter(exc => exc.detail.pension_not_insured && exc.detail.continues_won == null && !exc.detail.last_reason) },
    { label: "payrollRun.exceptions.selectUninsuredAgain", uninsured: true, again: true, rows: open.filter(exc => exc.detail.pension_not_insured && exc.detail.last_reason) },
  ] satisfies { label: Parameters<typeof t>[0]; apart?: PayrollException[]; under60?: boolean; after60?: boolean; uninsured?: boolean; again?: boolean; rows: PayrollException[] }[]).filter(({ rows }) => rows.length > 1).map(kind => {
    const ticked = kind.rows.filter(exc => ticks.about[exc.id] != null);
    return {
      ...kind,
      selected: ticked.filter(exc => ticks.about[exc.id] === about(exc)).map(exc => exc.id),
      // A question that changed after it was ticked is not ticked any more, and the form names it.
      changed: ticked.filter(exc => ticks.about[exc.id] !== about(exc)),
    };
  });
  const tick = (label: string, ids: readonly string[]) => setTicks({ at: kinds.some(kind => kind.selected.length) ? ticks.at : shown,
    about: Object.fromEntries(kinds.flatMap(kind => kind.rows.flatMap(exc => ((kind.label === label ? ids : kind.selected).includes(exc.id) ? [[exc.id, about(exc)]]
      : kind.changed.includes(exc) ? [[exc.id, ticks.about[exc.id]!]] : [])))) });
  // Rows move when one leaves the list, and when a card above them that answers several appears, grows or goes away. One that
  // offers last year's reasons takes another form with the first tick.
  const forms = kinds.map(kind => `${kind.label}:${kind.again && kind.selected.length > 0}:${kind.changed.length}`);
  const still = useSettled(exceptions.data && `${questions.gone}:${forms.join()}:${ticks.at}`);
  const moving = !settled || !still;

  const resolveCmd = useCommand({
    run: async ({ exceptionId, ...answer }: { exceptionId: string } & Parameters<typeof resolvePayrollException>[2]) => {
      try {
        questions.settle(await resolvePayrollException(detail.run.id, exceptionId, answer));
      } catch (error) {
        if (isStaleVersion(error)) setHoldTarget(target => target && { exception: target.exception });
        throw error;
      }
    },
    invalidates: ["/api/v1/payroll"],
    awaitFirstRead: true,
    announce: () => t("payrollRun.exceptions.resolvedDone"),
    onSuccess: () => {
      setHoldTarget(null);
      setHoldReason("");
    },
  });

  const resolveSelected = useCommand({
    run: (answer: Parameters<typeof resolvePayrollExceptions>[1]) => resolvePayrollExceptions(detail.run.id, answer).catch((error) => {
      if (isStaleVersion(error)) setTicks(({ about }) => ({ about }));
      throw error;
    }),
    invalidates: ["/api/v1/payroll"],
    awaitFirstRead: true,
    announce: () => t("payrollRun.exceptions.resolvedDone"),
    onSuccess: () => setTicks({ about: {} }),
  });
  const pending = resolveCmd.isPending || resolveSelected.isPending;
  // Any other refusal was about the figures the answer was for, and goes away with them.
  const refused = (cmd: typeof resolveCmd | typeof resolveSelected) =>
    cmd.isPending || isStaleVersion(cmd.error) || cmd.variables?.expected_version === (shown ?? undefined) ? cmd.error : null;
  const refusal = refused(resolveCmd) ?? refused(resolveSelected);

  if (tab === "preflight") {
    return (
      <div className={s.paneDetail}>
        <QueryState q={preflight} compact>
          {(data) => (
            <Card title={t("payrollRun.tool.preflight")}>
              <KeyValue
                density="dense"
                label={t("payrollRun.tool.preflight")}
                items={data.checks.map((c, idx) => ({
                  key: `${c.key}-${idx}`,
                  label: preflightLabel(c),
                  value: (
                    <div className={s.headActions}>
                      <PreflightFinding check={c} />
                      {c.key === "period_lock" && !c.ok && <LockRunPeriod run={detail.run} check={c} />}
                    </div>
                  ),
                }))}
              />
            </Card>
          )}
        </QueryState>
      </div>
    );
  }

  if (tab === "delivery") return <RunDeliveryPane detail={detail} />;

  const held = holdTarget && (exceptions.data?.items.find(exc => exc.id === holdTarget.exception.id) ?? holdTarget.exception);
  const answerSelected = (ids: readonly string[], action: "CONFIRM" | "HOLD", reason?: string) =>
    resolveSelected.mutate({ action, reason, exception_ids: [...ids], expected_version: ticks.at ?? shown ?? undefined });
  const confirmException = (exc: PayrollException) => {
    resolveCmd.mutate({ exceptionId: exc.id, action: "CONFIRM", expected_version: deciding ?? undefined });
  };

  return (
    <div className={s.paneDetail}>
      <CommandError error={refusal} own={payrollLifecycleError}>{refusedSource(refusal) && <div><bdi>{refusedSource(refusal)}</bdi></div>}</CommandError>
      <QueryState q={exceptions} compact>
        {(page) => {
          return (
            <div className={s.sectionStack}>
              {!page.items.length && <Banner tone="info">{t("payrollRun.exceptions.empty")}</Banner>}
              {kinds.map(({ label, apart, under60, after60, uninsured, again, rows, selected, changed }) => {
                const kept = again ? rows.filter(exc => !picked[exc.id]).map(exc => exc.id) : [];
                return <AnswerSelected key={label} label={t(label, { count: rows.length })} uninsured={uninsured}
                  own={under60
                    ? <Button size="sm" variant="primary" disabled={pending || moving || !selected.length} onClick={() => answerSelected(selected, "CONFIRM")}>{t("payrollRun.exceptions.under60Selected", { count: selected.length })}</Button>
                    : after60 && <PensionQuestion run={detail.run.id} employees={rows.flatMap(exc => (selected.includes(exc.id) ? exc.employee_id! : []))} blocked={pending || moving} />}
                  keep={kept.length} onKeep={() => resolveSelected.mutate({ action: "CONFIRM", exception_ids: kept, expected_version: shown ?? undefined })}
                  open={rows.map(exc => exc.id)} selected={selected} changed={changed.map(exc => exc.employee_display_name)}
                  apart={apart?.map(exc => exc.employee_display_name)} holdEffect={apart && holdEffect(rows[0]!)}
                  onSelect={ids => tick(label, ids)} pending={pending || moving}
                  onAnswer={(action, reason) => answerSelected(selected, action, reason)} />;
              })}
              {questions.rows.map((exc) => {
                const kind = kinds.find(({ rows }) => rows.includes(exc));
                return (
                <Card
                  key={exc.id}
                  title={kind
                    ? <Check checked={kind.selected.includes(exc.id)} onChange={on => tick(kind.label, on ? [...kind.selected, exc.id] : kind.selected.filter(id => id !== exc.id))}>{exc.employee_display_name}</Check>
                    : exc.employee_display_name}
                  tools={
                    <Chip tone={exc.status === "OPEN" ? (exc.severity === "danger" ? "danger" : "warn") : "ok"}>
                      {t(`payrollRun.exceptions.status.${exc.status}`)}
                    </Chip>
                  }
                >
                  <div className={s.sectionStack}>
                    <ExceptionAbout exc={exc} line={detail.lines.find(({ id }) => id === exc.line_id)} onFind={() => onFind?.(exc.employee_display_name)} />
                    {awaitsSource(exc) && <div>{t("payrollRun.error.payroll_overtime_not_itemized")}</div>}
                    <CarriedPay exc={exc} />
                    <div className={s.headActions}>
                      {exc.status === "HELD" && <Chip tone="info">{t("payroll.run.heldPaid")}</Chip>}
                      {exc.carried_from_run_id && <Chip tone="info">{t("payrollRun.exceptions.carried")}</Chip>}
                      {exc.employee_id && (
                        <Link to="/people/$id" params={{ id: exc.employee_id }} preload={false}
                          className={buttonClass("ghost", { size: "sm", className: s.nowrap })}>
                          {t("payroll.run.openCard")}
                        </Link>
                      )}
                      {exc.detail.no_pay_group && (
                        <Link to="/payroll/setup/members" className={buttonClass("ghost", { size: "sm", className: s.nowrap })}>
                          {t("payroll.members.title")}
                        </Link>
                      )}
                      {exc.status === "OPEN" && (
                        <>
                          <DayLinks exc={exc} />
                          {exc.detail.continues_won != null && exc.employee_id ? (
                            <PensionQuestion run={detail.run.id} employees={[exc.employee_id]} won={exc.detail.continues_won} listed={Boolean(kind)} blocked={pending || moving} />
                          ) : exc.detail.pension_not_insured ? (
                            <UninsuredAnswer last={exc.detail.last_reason} onPick={reason => setPicked({ ...picked, [exc.id]: reason !== exc.detail.last_reason })} blocked={pending || moving} onAnswer={reason =>
                              resolveCmd.mutate({ exceptionId: exc.id, action: "CONFIRM", reason, expected_version: deciding ?? undefined })} />
                          ) : <>
                          <Button
                            size="sm"
                            variant="primary"
                            className={s.nowrap}
                            disabled={pending || moving || awaitsCorrection(exc) || awaitsSource(exc)}
                            onClick={() => confirmException(exc)}
                          >
                            {t(exc.detail.birth_date_missing ? "payrollRun.exceptions.under60" : "payrollRun.exceptions.confirm")}
                          </Button>
                          {!exc.detail.birth_date_missing && <Button
                            size="sm"
                            variant="secondary"
                            className={s.nowrap}
                            disabled={pending || awaitsSource(exc)}
                            onClick={() => {
                              setHoldTarget({ exception: exc, opened: shown });
                              setHoldReason("");
                            }}
                          >
                            {t("payrollRun.exceptions.hold")}
                          </Button>}
                          </>}
                        </>
                      )}
                    </div>
                  </div>
                </Card>
                );
              })}
              <Pager offset={offset} limit={page.limit} total={page.total} onPage={setOffset} />
            </div>
          );
        }}
      </QueryState>
      {held && (
        <Composer
          open
          title={t("payrollRun.exceptions.hold")}
          subtitle={<>{held.employee_display_name} · <ExceptionSummary exc={held} /></>}
          action={{ kind: "payrollRun", mode: "record" }}
          onClose={() => setHoldTarget(null)}
          pending={resolveCmd.isPending}
          error={resolveCmd.error}
          notice={<CommandError error={resolveCmd.error} own={payrollLifecycleError} />}
          consequence={holdEffect(held)}
          dirty={Boolean(holdReason)}
          blocked={!settled ? { reason: t("payrollRun.error.stale_version") }
            : !holdReason.trim() ? { reason: t("payrollRun.exceptions.holdReason") } : undefined}
          onSubmit={() => {
            resolveCmd.mutate({ exceptionId: held.id, action: "HOLD", reason: holdReason.trim(), expected_version: deciding ?? undefined });
          }}
        >
          <Field label={t("payrollRun.exceptions.holdReason")} required>
            {(props) => <TextArea {...props} value={holdReason} onChange={(e) => setHoldReason(e.target.value)} />}
          </Field>
        </Composer>
      )}
    </div>
  );
}
