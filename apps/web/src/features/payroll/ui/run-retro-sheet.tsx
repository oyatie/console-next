// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Banner } from "../../../ui/banner/banner";
import { Composer } from "../../../ui/composer/composer";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { TextInput } from "../../../ui/field/text-input";
import { StatRow } from "../../../ui/key-value/key-value";
import { RegisterSheetStack } from "../../../ui/patterns/register-totals-parts";
import { Receipt } from "../../../ui/receipt/receipt";
import { Table } from "../../../ui/table";
import {
  createPayrollRetroAdjustment,
  payrollRetroAdjustmentsQuery,
  type PayrollRetroAdjustment,
} from "../api";
import type { PayrollLineSummary, PayrollRunDetail } from "../domain/run-register";

const EDITABLE_STATUSES = new Set(["STAGED", "ATTENDANCE_CLOSED", "CALCULATED"]);
const PERIOD_RE = /^\d{4}-(0[1-9]|1[0-2])$/;

function parseSignedInt(raw: string): number | null {
  const cleaned = raw.trim().replaceAll(",", "");
  if (!cleaned) return 0;
  if (!/^-?\d+$/.test(cleaned)) return null;
  const parsed = Number.parseInt(cleaned, 10);
  return Number.isSafeInteger(parsed) ? parsed : null;
}

function fmtWon(won: number): string {
  return t("payroll.employee.won", { amount: fmtNumber(won) });
}

export function RunRetroSheet({
  detail,
  lines,
  onClose,
}: {
  detail: PayrollRunDetail;
  lines: readonly PayrollLineSummary[];
  onClose: () => void;
}) {
  const retroQuery = useQuery(payrollRetroAdjustmentsQuery(detail.run.id));
  const employeeOptions = useMemo(() => {
    const seen = new Map<string, string>();
    for (const line of lines) {
      if (line.employee_id && !seen.has(line.employee_id)) {
        seen.set(
          line.employee_id,
          line.employee_number ? `${line.employee_display_name} (${line.employee_number})` : line.employee_display_name,
        );
      }
    }
    return [...seen.entries()].map(([id, label]) => ({ id, label }));
  }, [lines]);

  const [employeeId, setEmployeeId] = useState(employeeOptions[0]?.id ?? "");
  const [sourcePeriod, setSourcePeriod] = useState(detail.run.attribution_month ?? "");
  const [reason, setReason] = useState("");
  const [deltaBase, setDeltaBase] = useState("0");
  const [deltaOvertime, setDeltaOvertime] = useState("0");
  const [deltaTaxable, setDeltaTaxable] = useState("0");
  const [deltaNontaxable, setDeltaNontaxable] = useState("0");
  const [savedNotice, setSavedNotice] = useState(false);

  const editable = EDITABLE_STATUSES.has(detail.run.status);
  const baseWon = parseSignedInt(deltaBase);
  const otWon = parseSignedInt(deltaOvertime);
  const taxableWon = parseSignedInt(deltaTaxable);
  const nontaxableWon = parseSignedInt(deltaNontaxable);
  const allValidInts = baseWon !== null && otWon !== null && taxableWon !== null && nontaxableWon !== null;
  const nonZero = allValidInts && (baseWon !== 0 || otWon !== 0 || taxableWon !== 0 || nontaxableWon !== 0);
  const formValid = Boolean(
    editable && employeeId && PERIOD_RE.test(sourcePeriod.trim()) && reason.trim().length > 0 && nonZero,
  );

  const cmd = useCommand({
    run: (_input: void, key) =>
      createPayrollRetroAdjustment(
        detail.run.id,
        {
          employee_id: employeeId,
          source_period: sourcePeriod.trim(),
          reason: reason.trim(),
          delta_base_won: baseWon ?? 0,
          delta_overtime_won: otWon ?? 0,
          delta_taxable_won: taxableWon ?? 0,
          delta_nontaxable_won: nontaxableWon ?? 0,
        },
        key,
      ),
    invalidates: ["/api/v1/payroll"],
    awaitFirstRead: true,
    announce: () => t("payroll.retro.recorded"),
    onSuccess: () => {
      setReason("");
      setDeltaBase("0");
      setDeltaOvertime("0");
      setDeltaTaxable("0");
      setDeltaNontaxable("0");
      setSavedNotice(true);
    },
  });

  const items = retroQuery.data?.items ?? [];
  const totalDelta = items.reduce((sum, item) => sum + item.total_gross_delta_won, 0);

  return (
    <Composer
      open
      size="lg"
      title={t("payroll.retro.title")}
      subtitle={t("payroll.retro.subtitle")}
      action={{ kind: "payrollRetro", mode: "record" }}
      consequence={t("payroll.retro.consequence")}
      pending={cmd.isPending}
      error={cmd.error}
      dirty={Boolean(reason.trim() || nonZero)}
      notice={cmd.error ? <CommandError error={cmd.error} /> : undefined}
      onClose={onClose}
      blocked={
        formValid
          ? undefined
          : { reason: editable ? t("payroll.retro.missingFields") : t("payroll.retro.lockedStatus") }
      }
      onSubmit={() => {
        cmd.mutate(undefined);
      }}
    >
      <RegisterSheetStack>
        {savedNotice && <Receipt state="recorded" message={t("payroll.retro.recorded")} />}
        {!editable ? (
          <Banner tone="warn">{t("payroll.retro.lockedStatus")}</Banner>
        ) : (
          <Banner tone="info">{t("payroll.retro.recalcHint")}</Banner>
        )}
        <QueryState q={retroQuery}>
          {() => (
            <>
              <StatRow
                label={t("payroll.retro.title")}
                items={[
                  { key: "count", label: t("payroll.retro.count"), value: fmtNumber(items.length) },
                  { key: "total", label: t("payroll.retro.totalDelta"), value: fmtWon(totalDelta) },
                ]}
              />
              {items.length === 0 ? (
                <p className="muted t-sm">{t("payroll.retro.empty")}</p>
              ) : (
                <Table<PayrollRetroAdjustment>
                  label={t("payroll.retro.title")}
                  rows={items}
                  rowId={(row) => row.id}
                  columns={[
                    { header: t("payroll.retro.col.employee"), card: "title", rowHeader: true, cell: (row) => row.employee_display_name || row.employee_id },
                    { header: t("payroll.retro.col.period"), card: "fact", cell: (row) => row.source_period },
                    { header: t("payroll.retro.col.reason"), card: "fact", cell: (row) => row.reason },
                    { header: t("payroll.retro.col.delta"), card: "status", cell: (row) => <bdi className="num">{fmtWon(row.total_gross_delta_won)}</bdi> },
                  ]}
                />
              )}
            </>
          )}
        </QueryState>
        {editable && (
          <>
            <Field label={t("payroll.retro.employee")} required>
              {(control) => (
                <SelectInput {...control} value={employeeId} onChange={(e) => setEmployeeId(e.target.value)}>
                  <option value="" disabled>{t("payroll.retro.employeePlaceholder")}</option>
                  {employeeOptions.map((opt) => (
                    <option key={opt.id} value={opt.id}>{opt.label}</option>
                  ))}
                </SelectInput>
              )}
            </Field>
            <Field label={t("payroll.retro.sourcePeriod")} required>
              {(control) => (
                <TextInput {...control} value={sourcePeriod} placeholder="2026-09" maxLength={7} onChange={(e) => setSourcePeriod(e.target.value)} />
              )}
            </Field>
            <Field label={t("payroll.retro.reason")} required>
              {(control) => (
                <TextInput {...control} value={reason} placeholder={t("payroll.retro.reasonPlaceholder")} maxLength={240} onChange={(e) => setReason(e.target.value)} />
              )}
            </Field>
            <div className="row">
              <Field label={t("payroll.retro.deltaBase")} required={false}>
                {(control) => <TextInput {...control} inputMode="numeric" value={deltaBase} onChange={(e) => setDeltaBase(e.target.value)} />}
              </Field>
              <Field label={t("payroll.retro.deltaOvertime")} required={false}>
                {(control) => <TextInput {...control} inputMode="numeric" value={deltaOvertime} onChange={(e) => setDeltaOvertime(e.target.value)} />}
              </Field>
            </div>
            <div className="row">
              <Field label={t("payroll.retro.deltaTaxable")} required={false}>
                {(control) => <TextInput {...control} inputMode="numeric" value={deltaTaxable} onChange={(e) => setDeltaTaxable(e.target.value)} />}
              </Field>
              <Field label={t("payroll.retro.deltaNontaxable")} required={false}>
                {(control) => <TextInput {...control} inputMode="numeric" value={deltaNontaxable} onChange={(e) => setDeltaNontaxable(e.target.value)} />}
              </Field>
            </div>
          </>
        )}
      </RegisterSheetStack>
    </Composer>
  );
}
