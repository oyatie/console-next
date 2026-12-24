// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate, fmtDateTime, fmtNumber } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { useSettled } from "../../../lib/react/settled";
import { useSteadyRows } from "../../../lib/react/steady-rows";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button-base";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { Composer } from "../../../ui/composer/composer";
import { Field } from "../../../ui/field/field";
import { KeyValue } from "../../../ui/key-value/key-value";
import { TextArea } from "../../../ui/field/text-area";
import { Pager } from "../../../ui/pager";
import { Table } from "../../../ui/table";
import {
  payrollClosePreflightQuery,
  payrollExceptionsQuery,
  payrollPayslipDeliveryQuery,
  resolvePayrollException,
  type PayrollException,
} from "../api";
import { isStaleVersion, payrollLifecycleError, preflightNote } from "../present";
import type { PayrollRunDetail } from "../domain/run-register";
import { UnlinkedRecipients, UnpaidHeld } from "./run-delivery-unlinked";
import { LockRunPeriod } from "./run-period-lock";
import { UnpaidByBankFile } from "./run-unpaid-transfers";
import s from "./payroll-console.module.css";

export type RunSideTab = "preflight" | "exceptions" | "delivery";

const PAGE_SIZE = 50;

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
    ...payrollExceptionsQuery(detail.run.id, { offset, limit: PAGE_SIZE }),
    enabled: tab === "exceptions",
  });
  const delivery = useQuery({
    ...payrollPayslipDeliveryQuery(detail.run.id, { offset, limit: PAGE_SIZE }),
    enabled: tab === "delivery",
  });
  const shown = exceptions.data?.decision_version;
  // The hold form keeps the version it opened over until a refusal says the run was calculated again.
  const [holdTarget, setHoldTarget] = useState<{ exception: PayrollException; opened?: typeof shown } | null>(null);
  const [holdReason, setHoldReason] = useState("");
  const deciding = holdTarget?.opened ?? shown;
  const settled = useSettled(deciding);
  const questions = useSteadyRows(tab === "exceptions" && exceptions.data ? `${offset}:${shown}` : null, exceptions.data?.items ?? []);
  const still = useSettled(String(questions.gone));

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
                  label:
                    c.key === "workplace_attendance_close"
                      ? t("payroll.preflight.workplaceClose")
                      : c.key === "period_lock"
                        ? t("attendance.close.periodLock")
                        : (c.label_ko ?? c.key),
                  value: (
                    <div className={s.headActions}>
                      <Chip tone={c.ok && !c.warn ? "ok" : c.warn ? "warn" : "danger"}>
                        {c.ok && !c.warn ? t("enum.checklistState.DONE") : c.warn ? t("attendance.close.warningChip") : t("attendance.close.blockerChip")}
                      </Chip>
                      {preflightNote(c.note) && <span>{preflightNote(c.note)}</span>}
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

  if (tab === "delivery") {
    return (
      <div className={s.paneDetail}>
        {detail.disbursement && (
          <Card title={t("payrollRun.delivery.title")}>
            <KeyValue
              density="dense"
              label={t("payrollRun.delivery.title")}
              items={[
                {
                  key: "status",
                  label: t("payrollRun.disbursement.statusLabel"),
                  value: (
                    <Chip tone={detail.disbursement.status === "PAID" ? "ok" : detail.disbursement.status === "FAILED" ? "danger" : "info"}>
                      {t(`payrollRun.disbursement.status.${detail.disbursement.status}`)}
                    </Chip>
                  ),
                },
                { key: "scheduled", label: t("payrollRun.disbursement.scheduledAt"), value: fmtDateTime(detail.disbursement.scheduled_at) },
                ...(detail.disbursement.attested_at
                  ? [{ key: "attested", label: t("attendance.close.pane.attestedAt"), value: fmtDateTime(detail.disbursement.attested_at) }]
                  : []),
              ]}
            />
          </Card>
        )}
        <UnpaidByBankFile summary={detail.bank_transfer} />
        <QueryState q={delivery} compact>
          {(summary) => (
            <>
              <UnlinkedRecipients people={summary.unlinked_employees ?? []} />
              <UnpaidHeld people={summary.unpaid_held ?? []} />
              <Card title={summary.total ? t("payrollRun.delivery.issuedCount", { issued: summary.issued, acknowledged: summary.acknowledged }) : t("payrollRun.delivery.empty")}>
                {summary.items.length > 0 && (
                  <Table
                    label={t("payrollRun.delivery.title")}
                    rows={summary.items}
                    rowId={(item) => item.inbox_doc_id}
                    density="compact"
                    mobileLayout="compact"
                    columns={[
                      {
                        header: t("payroll.run.col.name"),
                        card: "title",
                        cell: (item) => item.employee_display_name,
                      },
                      { header: t("attendance.close.closedAt"), card: "fact", cell: (item) => fmtDateTime(item.issued_at) },
                    ]}
                  />
                )}
                <Pager offset={offset} limit={PAGE_SIZE} total={summary.total} onPage={setOffset} />
                <div className={s.headActions}>
                  <Link to="/statutory" className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>
                    {t("payrollRun.tool.statutory")}
                  </Link>
                </div>
              </Card>
            </>
          )}
        </QueryState>
      </div>
    );
  }

  const held = holdTarget && (exceptions.data?.items.find(exc => exc.id === holdTarget.exception.id) ?? holdTarget.exception);
  const confirmException = (exc: PayrollException) => {
    resolveCmd.mutate({ exceptionId: exc.id, action: "CONFIRM", expected_version: deciding ?? undefined });
  };

  return (
    <div className={s.paneDetail}>
      <CommandError error={resolveCmd.error} own={payrollLifecycleError} />
      <QueryState q={exceptions} compact>
        {(page) => {
          return (
            <div className={s.sectionStack}>
              {!page.items.length && <Banner tone="info">{t("payrollRun.exceptions.empty")}</Banner>}
              {questions.rows.map((exc) => (
                <Card
                  key={exc.id}
                  title={exc.employee_display_name}
                  tools={
                    <Chip tone={exc.status === "OPEN" ? (exc.severity === "danger" ? "danger" : "warn") : "ok"}>
                      {t(`payrollRun.exceptions.status.${exc.status}`)}
                    </Chip>
                  }
                >
                  <div className={s.sectionStack}>
                    <div>{exceptionSummary(exc)}</div>
                    {exc.detail.attendance_holds?.map(hold => <div key={`${hold.entry_id}-${hold.from_minutes}-${hold.to_minutes}`}>
                      <time dateTime={hold.work_date}>{fmtDate(hold.work_date)}</time>{" · "}
                      {t("payrollRun.exceptions.interval", { start: shiftTime(hold.from_minutes), end: shiftTime(hold.to_minutes) })}
                      {hold.prior_rejection_reason && <> · {hold.prior_rejection_reason}</>}
                      <details><summary>{t("payrollRun.exceptions.workEvidence")}</summary>
                        <div>{t("payrollRun.exceptions.entry", { id: hold.entry_id })}</div>
                        {hold.prior_rejection_id && <div>{t("payrollRun.exceptions.rejection", { id: hold.prior_rejection_id })}</div>}
                      </details>
                    </div>)}
                    {exc.detail.declared_holds?.map(hold => <div key={hold.entry_id}>
                      <time dateTime={hold.work_date}>{fmtDate(hold.work_date)}</time>{" · "}
                      {t("payrollRun.exceptions.typed", { hours: `${Math.floor(hold.minutes / 60)}:${String(hold.minutes % 60).padStart(2, "0")}` })}
                      <details><summary>{t("payrollRun.exceptions.workEvidence")}</summary>
                        <div>{t("payrollRun.exceptions.entry", { id: hold.entry_id })}</div>
                      </details>
                    </div>)}
                    {exc.amount_delta_won != null && (
                      <div className="muted">{t("payroll.employee.won", { amount: fmtNumber(exc.amount_delta_won) })}</div>
                    )}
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
                          <Button
                            size="sm"
                            variant="primary"
                            className={s.nowrap}
                            disabled={resolveCmd.isPending || !settled || !still || Boolean((exc.detail.attendance_holds?.length || exc.detail.declared_holds?.length) && !exc.carried_from_run_id)}
                            onClick={() => confirmException(exc)}
                          >
                            {t("payrollRun.exceptions.confirm")}
                          </Button>
                          <Button
                            size="sm"
                            variant="secondary"
                            className={s.nowrap}
                            disabled={resolveCmd.isPending}
                            onClick={() => {
                              setHoldTarget({ exception: exc, opened: shown });
                              setHoldReason("");
                            }}
                          >
                            {t("payrollRun.exceptions.hold")}
                          </Button>
                        </>
                      )}
                    </div>
                  </div>
                </Card>
              ))}
              <Pager offset={offset} limit={PAGE_SIZE} total={page.total} onPage={setOffset} />
            </div>
          );
        }}
      </QueryState>
      {held && (
        <Composer
          open
          title={t("payrollRun.exceptions.hold")}
          subtitle={`${held.employee_display_name} · ${exceptionSummary(held)}`}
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

const span = ({ from, to }: { from: string; to: string }) => ({ from: fmtDate(from), to: fmtDate(to) });

function exceptionSummary(exc: PayrollException): string {
  const base = t(`payrollRun.exceptions.kind.${exc.kind}`);
  const { unlisted_days = [], awaited_days = [] } = exc.detail;
  if (unlisted_days.length || awaited_days.length) {
    return [
      ...unlisted_days.map((days) => t("payrollRun.exceptions.unlistedDays", span(days))),
      ...awaited_days.map((days) =>
        t("payrollRun.exceptions.awaitedDays", { ...span(days), group: days.pay_group ?? t("payrollRun.exceptions.anotherGroup") })),
    ].join(" · ");
  }
  const hours = typeof exc.detail.overtime_hours === "number" ? exc.detail.overtime_hours : null;
  if (exc.kind === "OVERTIME_ALLOWANCE" && hours !== null && hours > 0) {
    return t("payrollRun.exceptions.overtimeSummary", { summary: base, hours: fmtNumber(hours) });
  }
  return base || exc.summary_ko;
}

function shiftTime(minutes: number) {
  return String(Math.floor(minutes / 60)).padStart(2, "0") + ":" + String(minutes % 60).padStart(2, "0");
}
