// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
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
import { Table } from "../../../ui/table";
import {
  payrollClosePreflightQuery,
  payrollExceptionsQuery,
  payrollPayslipDeliveryQuery,
  resolvePayrollException,
  resolvePayrollExceptions,
  type PayrollException,
} from "../api";
import { payrollLifecycleError, preflightLabel } from "../present";
import type { PayrollRunDetail } from "../domain/run-register";
import { AnswerSelected } from "./answer-selected";
import { ExceptionAbout } from "./exception-about";
import { PreflightFinding } from "./preflight-finding";
import { UnlinkedRecipients, UnpaidHeld } from "./run-delivery-unlinked";
import { LockRunPeriod } from "./run-period-lock";
import { UnpaidByBankFile } from "./run-unpaid-transfers";
import s from "./payroll-console.module.css";

export type RunSideTab = "preflight" | "exceptions" | "delivery";

const PAGE_SIZE = 50;
/** People answered together are on one page. */
const QUESTIONS = 200;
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
  const delivery = useQuery({
    ...payrollPayslipDeliveryQuery(detail.run.id, { offset, limit: PAGE_SIZE }),
    enabled: tab === "delivery",
  });
  const [holdTarget, setHoldTarget] = useState<PayrollException | null>(null);
  const [holdReason, setHoldReason] = useState("");
  const [checked, setChecked] = useState<readonly string[]>([]);

  const resolveCmd = useCommand({
    run: ({ exceptionId, action, reason }: { exceptionId: string; action: "CONFIRM" | "HOLD"; reason?: string }) =>
      resolvePayrollException(detail.run.id, exceptionId, { action, ...(reason ? { reason } : {}) }),
    invalidates: ["/api/v1/payroll"],
    awaitFirstRead: true,
    announce: () => t("payrollRun.exceptions.resolvedDone"),
    onSuccess: () => {
      setHoldTarget(null);
      setHoldReason("");
    },
  });

  const resolveSelected = useCommand({
    run: (answer: Parameters<typeof resolvePayrollExceptions>[1]) => resolvePayrollExceptions(detail.run.id, answer),
    invalidates: ["/api/v1/payroll"],
    awaitFirstRead: true,
    announce: () => t("payrollRun.exceptions.resolvedDone"),
    onSuccess: () => setChecked([]),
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

  const confirmException = (exc: PayrollException) => {
    resolveCmd.mutate({ exceptionId: exc.id, action: "CONFIRM" });
  };

  return (
    <div className={s.paneDetail}>
      <CommandError error={resolveCmd.error ?? resolveSelected.error} own={payrollLifecycleError} />
      <QueryState q={exceptions} compact>
        {(page) => {
          const open = page.items.filter(exc => exc.status === "OPEN" && exc.detail.uncounted_days?.length).map(exc => exc.id);
          const selected = open.filter(id => checked.includes(id));
          return (
            <div className={s.sectionStack}>
              {!page.items.length && <Banner tone="info">{t("payrollRun.exceptions.empty")}</Banner>}
              {open.length > 1 && (
                <AnswerSelected open={open} selected={selected} onSelect={setChecked} pending={pending}
                  onAnswer={(action, reason) => resolveSelected.mutate({ action, reason, exception_ids: selected })} />
              )}
              {page.items.map((exc) => (
                <Card
                  key={exc.id}
                  title={open.length > 1 && open.includes(exc.id)
                    ? <Check checked={selected.includes(exc.id)} onChange={on => setChecked(on ? [...selected, exc.id] : selected.filter(id => id !== exc.id))}>{exc.employee_display_name}</Check>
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
                          <Button
                            size="sm"
                            variant="primary"
                            className={s.nowrap}
                            disabled={pending || awaitsCorrection(exc)}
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
                              setHoldTarget(exc);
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
              <Pager offset={offset} limit={page.limit} total={page.total} onPage={setOffset} />
            </div>
          );
        }}
      </QueryState>
      {holdTarget && (
        <Composer
          open
          title={t("payrollRun.exceptions.hold")}
          subtitle={holdTarget.employee_display_name}
          action={{ kind: "payrollRun", mode: "record" }}
          onClose={() => setHoldTarget(null)}
          pending={resolveCmd.isPending}
          error={resolveCmd.error}
          notice={<CommandError error={resolveCmd.error} own={payrollLifecycleError} />}
          dirty={Boolean(holdReason)}
          blocked={!holdReason.trim() ? { reason: t("payrollRun.exceptions.holdReason") } : undefined}
          onSubmit={() => {
            resolveCmd.mutate({ exceptionId: holdTarget.id, action: "HOLD", reason: holdReason.trim() });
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
