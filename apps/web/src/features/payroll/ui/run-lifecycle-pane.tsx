// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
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
import { isStaleVersion, payrollLifecycleError, preflightLabel } from "../present";
import { daysByMonth } from "../domain/days-by-month";
import type { PayrollRunDetail } from "../domain/run-register";
import { AnswerSelected } from "./answer-selected";
import { ExceptionAbout, ExceptionSummary } from "./exception-about";
import { PreflightFinding } from "./preflight-finding";
import { RunDeliveryPane } from "./run-delivery-pane";
import { LockRunPeriod } from "./run-period-lock";
import { UninsuredAnswer } from "./uninsured-answer";
import s from "./payroll-console.module.css";

export type RunSideTab = "preflight" | "exceptions" | "delivery";

/** People answered together are on one page. */
const QUESTIONS = 200;
const about = (exc: PayrollException) => JSON.stringify(exc.detail);
/** An open question that a correction has to come before. */
const awaitsCorrection = (exc: PayrollException) =>
  Boolean((exc.detail.attendance_holds?.length || exc.detail.declared_holds?.length) && !exc.carried_from_run_id);

export function RunLifecyclePane({
  tab,
  detail,
}: {
  tab: RunSideTab;
  detail: PayrollRunDetail;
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
  const deciding = holdTarget?.opened ?? shown;
  const settled = useSettled(deciding);
  const questions = useSteadyRows(tab === "exceptions" && exceptions.data ? `${offset}:${shown}` : null, exceptions.data?.items ?? []);
  const unrecorded = questions.rows.filter(exc => exc.status === "OPEN" && exc.detail.uncounted_days?.length);
  const open = unrecorded.map(exc => exc.id);
  const ticked = unrecorded.filter(exc => ticks.about[exc.id] != null);
  const selected = ticked.filter(exc => ticks.about[exc.id] === about(exc)).map(exc => exc.id);
  // A question that changed after it was ticked is not ticked any more, and the form names it.
  const changed = ticked.filter(exc => ticks.about[exc.id] !== about(exc));
  const tick = (ids: readonly string[]) => setTicks({ at: selected.length ? ticks.at : shown,
    about: Object.fromEntries(unrecorded.flatMap(exc => (ids.includes(exc.id) ? [[exc.id, about(exc)]] : changed.includes(exc) ? [[exc.id, ticks.about[exc.id]!]] : []))) });
  // Rows move when one leaves the list, and when the form above them that answers several appears, grows or goes away.
  const still = useSettled(exceptions.data && `${questions.gone}:${open.length > 1}:${selected.length > 0}:${changed.length}:${ticks.at}`);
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
  const confirmException = (exc: PayrollException) => {
    resolveCmd.mutate({ exceptionId: exc.id, action: "CONFIRM", expected_version: deciding ?? undefined });
  };

  return (
    <div className={s.paneDetail}>
      <CommandError error={resolveCmd.error ?? resolveSelected.error} own={payrollLifecycleError} />
      <QueryState q={exceptions} compact>
        {(page) => {
          return (
            <div className={s.sectionStack}>
              {!page.items.length && <Banner tone="info">{t("payrollRun.exceptions.empty")}</Banner>}
              {open.length > 1 && (
                <AnswerSelected open={open} selected={selected} changed={changed.map(exc => exc.employee_display_name)} onSelect={tick} pending={pending || moving}
                  onAnswer={(action, reason) => resolveSelected.mutate({ action, reason, exception_ids: selected, expected_version: ticks.at ?? shown ?? undefined })} />
              )}
              {questions.rows.map((exc) => (
                <Card
                  key={exc.id}
                  title={open.length > 1 && open.includes(exc.id)
                    ? <Check checked={selected.includes(exc.id)} onChange={on => tick(on ? [...selected, exc.id] : selected.filter(id => id !== exc.id))}>{exc.employee_display_name}</Check>
                    : exc.employee_display_name}
                  tools={
                    <Chip tone={exc.status === "OPEN" ? (exc.severity === "danger" ? "danger" : "warn") : "ok"}>
                      {t(`payrollRun.exceptions.status.${exc.status}`)}
                    </Chip>
                  }
                >
                  <div className={s.sectionStack}>
                    <ExceptionAbout exc={exc} />
                    <div className={s.headActions}>
                      {exc.status === "HELD" && <Chip tone="info">{t("payroll.run.heldPaid")}</Chip>}
                      {exc.carried_from_run_id && <Chip tone="info">{t("payrollRun.exceptions.carried")}</Chip>}
                      {exc.employee_id && (
                        <Link to="/people/$id" params={{ id: exc.employee_id }} preload={false}
                          className={buttonClass("ghost", { size: "sm", className: s.nowrap })}>
                          {t("payroll.run.openCard")}
                        </Link>
                      )}
                      {exc.status === "OPEN" && (
                        <>
                          {/* The timesheet knows whether the person's month is closed there, and by which lock. */}
                          {exc.employee_id && daysByMonth(exc.detail.uncounted_days ?? []).map(({ month, from, to }) => (
                            <Link key={month} to="/attendance" search={{ tab: "month", month, row: exc.employee_id!, from, to }} preload={false}
                              className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>
                              {t("payrollRun.exceptions.enterDays", { month: fmtMonth(month) })}
                            </Link>
                          ))}
                          {exc.detail.pension_not_insured ? (
                            <UninsuredAnswer blocked={pending || moving} onAnswer={reason =>
                              resolveCmd.mutate({ exceptionId: exc.id, action: "CONFIRM", reason, expected_version: deciding ?? undefined })} />
                          ) : <>
                          <Button
                            size="sm"
                            variant="primary"
                            className={s.nowrap}
                            disabled={pending || moving || awaitsCorrection(exc)}
                            onClick={() => confirmException(exc)}
                          >
                            {t("payrollRun.exceptions.confirm")}
                          </Button>
                          <Button
                            size="sm"
                            variant="secondary"
                            className={s.nowrap}
                            disabled={pending}
                            onClick={() => {
                              setHoldTarget({ exception: exc, opened: shown });
                              setHoldReason("");
                            }}
                          >
                            {t("payrollRun.exceptions.hold")}
                          </Button>
                          </>}
                        </>
                      )}
                    </div>
                  </div>
                </Card>
              ))}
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
