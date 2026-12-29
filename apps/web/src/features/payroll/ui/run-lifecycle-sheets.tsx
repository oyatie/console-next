// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtMinutes, fmtNumber } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { useSettled } from "../../../lib/react/settled";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Checks } from "../../../ui/choice/checks";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { Composer } from "../../../ui/composer/composer";
import { DateField } from "../../../ui/date/date-field";
import { Field, TextInput } from "../../../ui/field/field";
import { KeyValue } from "../../../ui/key-value/key-value";
import { TextArea } from "../../../ui/field/text-area";
import {
  attestPayrollDisbursement,
  calculatePayrollRun,
  closePayrollAttendance,
  decidePayrollRun,
  issuePayrollPayslips,
  payrollClosePreflightQuery,
  schedulePayrollDisbursement,
  submitPayrollRun,
  withdrawPayrollRun,
} from "../api";
import type { DisbursementStatus } from "../domain/disbursement";
import type { RunLifecycleSheetKind } from "../domain/run-lifecycle";
import type { PayrollRunDetail } from "../domain/run-register";
import { issuedReceipt, isStaleVersion, payrollLifecycleError, preflightLabel, refusedSource, runStatus, unpaidByBankFile } from "../present";

import { RunWageSources, type SourceSelection } from "./run-wage-sources";
import { PreflightFinding } from "./preflight-finding";
import { usePaymentStep } from "./use-payment-step";
import s from "./payroll-console.module.css";

export function RunLifecycleSheet({
  kind,
  detail,
  runHeadcount,
  bankHoldCount,
  onClose,
}: {
  kind: RunLifecycleSheetKind;
  detail: PayrollRunDetail;
  runHeadcount: number;
  bankHoldCount: number;
  onClose: () => void;
}) {
  const [source, setSource] = useState<SourceSelection>({});
  const today = todayKst();
  const [attest, setAttest] = useState<string[]>([]);
  const [decision, setDecision] = useState<"APPROVE" | "REJECT">("APPROVE");
  const [decisionReason, setDecisionReason] = useState("");
  // The run as it stood when the sheet opened, so figures read again under the pointer are never decided unseen. A
  // refusal says they changed; from then on the ones on screen are decided, once they have been there for a moment.
  const [opened, setOpened] = useState(detail.decision_version);
  const deciding = opened ?? detail.decision_version;
  const settled = useSettled(deciding);
  const [scheduledDate, setScheduledDate] = useState(detail.run.pay_date ?? "");
  const [scheduledTime, setScheduledTime] = useState("");
  const [invalidDate, setInvalidDate] = useState(false);
  const [checkedAt, setCheckedAt] = useState(Date.now);
  const scheduledAt = `${scheduledDate}T${scheduledTime}:00+09:00`;
  const payment = usePaymentStep(detail.disbursement?.status);
  const [disbursementReason, setDisbursementReason] = useState("");
  // Whom the bank file leaves unpaid, shown before anyone attests it paid.
  const unpaid = unpaidByBankFile(detail.bank_transfer);
  const unpaidHours = detail.overtime_without_pay;

  const preflight = useQuery({
    ...payrollClosePreflightQuery(detail.run.id),
    enabled: kind === "closeAttendance",
  });

  const cmd = useCommand({
    run: async (_: void, key: string) => {
      switch (kind) {
        case "closeAttendance":
          return closePayrollAttendance(detail.run.id);
        case "calculate":
          return calculatePayrollRun(detail.run.id, source.rows, key);
        case "submit":
          return submitPayrollRun(detail.run.id);
        case "decide":
          return decidePayrollRun(detail.run.id, {
            decision,
            expected_version: deciding ?? undefined,
            ...(decisionReason.trim() ? { reason: decisionReason.trim() } : {}),
          }).catch((error) => {
            if (isStaleVersion(error)) setOpened(undefined);
            throw error;
          });
        case "withdraw":
          return withdrawPayrollRun(detail.run.id);
        case "scheduleDisbursement":
          return schedulePayrollDisbursement(detail.run.id, scheduledAt);
        case "attestDisbursement":
          return attestPayrollDisbursement(detail.run.id, {
            status: payment.step!,
            ...(disbursementReason.trim() ? { reason: disbursementReason.trim() } : {}),
          }).catch(payment.refused);
        case "issuePayslips":
          return issuePayrollPayslips(detail.run.id);
      }
    },
    invalidates: ["/api/v1/payroll"],
    awaitFirstRead: true,
    announce: (out) => {
      switch (kind) {
        case "closeAttendance":
          return t("payrollRun.closeAttendance.done");
        case "calculate":
          return t("payrollRun.calculate.done");
        case "submit":
          return t("payrollRun.submit.done");
        case "decide":
          return t("payrollRun.decision.done");
        case "withdraw":
          return t("payrollRun.withdraw.done");
        case "scheduleDisbursement":
          return t("payrollRun.disbursement.scheduleDone");
        case "attestDisbursement":
          return t("payrollRun.disbursement.attestDone");
        case "issuePayslips":
          return issuedReceipt(out as Awaited<ReturnType<typeof issuePayrollPayslips>>);
      }
    },
    onSuccess: () => onClose(),
  });

  const refused = refusedSource(cmd.error);
  // A line the calculation held: the server refuses the submission for it, as it does for an open exception.
  // With every line held it sends no calculation, though the run stays calculated.
  const heldLines = detail.calculation?.blocked_lines ?? (detail.run.status === "CALCULATED" ? runHeadcount : 0);
  const attention = Math.max(detail.exceptions_open, heldLines);
  const title = (() => {
    switch (kind) {
      case "closeAttendance":
        return t("payrollRun.cta.closeAttendance");
      case "calculate":
        return t("payrollRun.cta.calculate");
      case "submit":
        return t("payroll.run.submitSheetTitle");
      case "decide":
        return t("payrollRun.cta.decide");
      case "withdraw":
        return t("payrollRun.cta.withdraw");
      case "scheduleDisbursement":
        return t("payrollRun.cta.scheduleDisbursement");
      case "attestDisbursement":
        return t("payrollRun.cta.attestDisbursement");
      case "issuePayslips":
        return t("payrollRun.cta.issuePayslips");
    }
  })();

  const actionMode = {
    calculate: "calculate", submit: "request", withdraw: "withdraw", scheduleDisbursement: "schedule",
    issuePayslips: "issue", closeAttendance: "complete", attestDisbursement: "record",
    decide: decision === "APPROVE" ? "approve" : "reject",
  } as const;

  const blockedReason = (() => {
    if (kind === "calculate" && (source.error || source.message)) return source.error ?? source.message;
    if (kind === "closeAttendance") {
      if (preflight.isFetching || !preflight.isSuccess || !preflight.data.can_close) return t("payrollRun.error.preflight_blocked");
      if (!attest.includes("attest")) return t("payrollRun.closeAttendance.attest");
    }
    if (kind === "submit" && detail.exceptions_open > 0) {
      return t("payrollRun.blocked.exceptionsOpen", { count: detail.exceptions_open });
    }
    if (kind === "submit" && heldLines > 0) return t("payroll.run.attentionNote");
    if (kind === "decide" && detail.run.status !== "SUBMITTED" && !cmd.isPending) return t("approvals.viewer.unavailable");
    if (kind === "decide" && !settled) return t("payrollRun.error.stale_version");
    if (kind === "decide" && decision === "REJECT" && !decisionReason.trim()) return t("payrollRun.decision.rejectRequiresReason");
    if (kind === "scheduleDisbursement" && (invalidDate || !scheduledDate)) return t("payrollRun.disbursement.scheduledAt");
    if (kind === "scheduleDisbursement" && !(Date.parse(scheduledAt) > checkedAt)) {
      return t("payrollRun.disbursement.futureTime");
    }
    if (kind === "attestDisbursement" && !payment.step) return t("payrollRun.disbursement.status.PAID");
    if (kind === "attestDisbursement" && !payment.settled) return t("crud.refused.stale_revision");
    if (kind === "attestDisbursement" && payment.step === "FAILED" && !disbursementReason.trim()) {
      return t("payrollRun.disbursement.failedRequiresReason");
    }
    return null;
  })();

  return (
    <Composer
      open
      title={title}
      action={{ kind: kind === "attestDisbursement" ? "payment" : "payrollRun", mode: actionMode[kind] }}
      tone={kind === "decide" && decision === "REJECT" ? "danger" : "primary"}
      onClose={onClose}
      pending={cmd.isPending}
      loading={kind === "closeAttendance" && preflight.isPending}
      error={cmd.error}
      notice={<CommandError error={cmd.error} own={payrollLifecycleError}>{refused && <div><bdi>{refused}</bdi></div>}</CommandError>}
      consequence={kind === "submit" ? t("payroll.run.submitSheetConsequence")
        : kind === "attestDisbursement" && payment.step === "SUBMITTED_TO_BANK" ? t("payrollRun.disbursement.copyOnly") : undefined}
      dirty={Boolean(source.rows || source.error || source.message) || attest.length > 0 || Boolean(decisionReason || disbursementReason || scheduledTime) || scheduledDate !== (detail.run.pay_date ?? "")}
      blocked={blockedReason ? { reason: blockedReason } : undefined}
      onSubmit={() => {
        if (blockedReason) return false;
        const now = Date.now();
        if (kind === "scheduleDisbursement" && !(Date.parse(scheduledAt) > now)) {
          setCheckedAt(now);
          return false;
        }
        cmd.mutate(undefined);
      }}
    >
      <KeyValue
        readOnly
        items={[
          { key: "status", label: t("payroll.status"), value: runStatus(detail.run.status) },
          { key: "target", label: t("payroll.run.statTarget"), value: t("payroll.run.personCount", { count: runHeadcount }) },
          {
            key: "net",
            label: t("payroll.run.statNet"),
            value:
              detail.calculation?.total_net_won != null
                ? t("payroll.employee.won", { amount: fmtNumber(detail.calculation.total_net_won) })
                : "—",
          },
          {
            key: "holds",
            label: t("payroll.run.precheckTitle"),
            value:
              bankHoldCount > 0
                ? t("payroll.run.missingBankChip", { count: bankHoldCount })
                : attention > 0
                  ? t("payroll.run.attentionChip", { count: attention })
                  : t("payroll.run.bankRegistered"),
          },
          ...(unpaidHours ? [{ key: "overtime", label: t("approvals.payrollFact.overtime_without_pay"),
            value: t("payrollRun.overtime.summary", { count: unpaidHours.people, hours: fmtMinutes(unpaidHours.minutes) }) }] : []),
        ]}
      />

      {kind === "calculate" && detail.lines.some(line => line.time_source === "CLOSED_ATTENDANCE") && <p>{t("payrollRun.calculate.closedHours")}</p>}
      {kind === "calculate" && <RunWageSources lines={detail.lines} selection={source} onChange={next => { setSource(next); if (next.rows) cmd.reset(); }} />}
      {kind === "closeAttendance" && (
        <>
          {preflight.isError && (
            <>
              <CommandError read error={preflight.error} />
              <Button onClick={() => void preflight.refetch()} disabled={preflight.isFetching}>{t("common.retry")}</Button>
            </>
          )}
          {preflight.isSuccess && (
            <KeyValue
              density="dense"
              label={t("payrollRun.tool.preflight")}
              items={preflight.data.checks.map((c, i) => ({
                key: `${c.key}-${i}`,
                label: preflightLabel(c),
                value: (
                  <div className={s.headActions}>
                    <PreflightFinding check={c} run={detail.run} />
                    {c.key === "attendance_material" && c.note?.startsWith("attendance_missing:") && (
                      <Link to="/attendance" search={{ tab: "close", month: (detail.run.variable_period_start ?? detail.run.period_start).slice(0, 7) }} className={buttonClass("secondary", { size: "sm", className: s.nowrap })}>
                        {t("attendance.tab.close")}
                      </Link>
                    )}
                  </div>
                ),
              }))}
            />
          )}
          {preflight.isSuccess && preflight.data.can_close && (
            <Checks label={t("payrollRun.cta.closeAttendance")} items={[{ id: "attest", label: t("payrollRun.closeAttendance.attest") }]} value={attest} onChange={setAttest} />
          )}
        </>
      )}

      {kind === "decide" && (
        <>
          <ChoiceField
            label={t("payrollRun.cta.decide")} required
            options={[{ value: "APPROVE", label: t("payrollRun.decision.approve") }, { value: "REJECT", label: t("payrollRun.decision.reject") }]}
            value={decision} onChange={(next) => setDecision(next as "APPROVE" | "REJECT")}
          />
          <Field label={t("payrollRun.decision.reasonLabel")} required={decision === "REJECT"}>
            {(props) => <TextArea {...props} value={decisionReason} onChange={(e) => setDecisionReason(e.target.value)} />}
          </Field>
        </>
      )}

      {kind === "scheduleDisbursement" && (<>
        <DateField label={t("payrollRun.disbursement.scheduledAt")} required today={today} value={scheduledDate} onChange={setScheduledDate} onInvalid={setInvalidDate} />
        <Field label={t("payrollRun.disbursement.time")} required>{props => <TextInput {...props} type="time" value={scheduledTime} onChange={e => setScheduledTime(e.target.value)} />}</Field>
      </>)}

      {kind === "attestDisbursement" && (
        <>
          {payment.step && <ChoiceField
            label={t("payrollRun.disbursement.statusLabel")} required
            options={payment.steps.map((status) => ({ value: status, label: t(`payrollRun.disbursement.status.${status}`) }))}
            value={payment.step} onChange={(next) => payment.choose(next as DisbursementStatus)}
          />}
          {payment.step === "PAID" && unpaid && (
            <KeyValue readOnly density="dense" label={unpaid.title} items={unpaid.rows.map((row) => ({ key: row.key, label: row.name, value: `${row.net} · ${row.reason}` }))} />
          )}
          {payment.step === "FAILED" && (
            <Field label={t("payrollRun.decision.reasonLabel")} required>
              {(props) => <TextArea {...props} value={disbursementReason} onChange={(e) => setDisbursementReason(e.target.value)} />}
            </Field>
          )}
        </>
      )}

    </Composer>
  );
}
