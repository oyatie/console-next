// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { isMessageId, t } from "@console/i18n";
import { SEARCH_DEBOUNCE_MS } from "../../../lib/freshness";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { Composer } from "../../../ui/composer/composer";
import { Field } from "../../../ui/field/field";
import { SelectInput } from "../../../ui/field/select-input";
import { TextInput } from "../../../ui/field/text-input";
import { KeyValue } from "../../../ui/key-value/key-value";
import { RegisterSheetStack } from "../../../ui/patterns/register-totals-parts";
import { Receipt } from "../../../ui/receipt/receipt";
import { Table } from "../../../ui/table";
import {
  createPayrollRetroAdjustment,
  payrollProvisionalSettlementQuery,
  payrollRetroAdjustmentsQuery,
  payrollRunQuery,
  type PayrollProvisionalSettlementReport,
  type PayrollRetroAdjustment,
} from "../api";
import { retroRequest, withdrawRequest, type RetroKind } from "../domain/retro-form";
import { fmtWon } from "../present";
import { RetroTotals } from "./retro-totals";
import type { PayrollRunDetail } from "../domain/run-register";

const PEOPLE_LIMIT = 20;
const KINDS = ["RETRO", "PROVISIONAL_SETTLEMENT"] as const satisfies readonly RetroKind[];
type Unavailable = PayrollProvisionalSettlementReport["unavailable"][number];

/** A person by name, or by employee number once the name is erased; never by an internal id. */
function personLabel(row: PayrollRetroAdjustment): string {
  if (row.employee_display_name) return row.employee_display_name;
  return row.employee_number ? t("payroll.retro.personNumberOnly", { number: row.employee_number }) : t("payroll.retro.personErased");
}

// A kind or reason this client does not know yet reads as unknown, never as its raw code.
function codeLabel(id: string): string {
  return isMessageId(id) ? t(id) : t("enum.unknown");
}

function UnavailableSettlements({ rows }: { rows: Unavailable[] }) {
  return (
    <Table<Unavailable>
      label={t("payroll.retro.unavailable.title")}
      rows={rows}
      rowId={(row) => `${row.employee_id ?? row.employee_display_name}-${row.reason}`}
      columns={[
        { header: t("payroll.retro.col.employee"), card: "title", rowHeader: true, cell: (row) => row.employee_display_name },
        { header: t("payroll.retro.unavailable.reason"), card: "status", cell: (row) => <Chip tone="warn">{codeLabel(`payroll.retro.unavailable.${row.reason}`)}</Chip> },
      ]}
    />
  );
}

export function RunRetroSheet({
  detail,
  onClose,
}: {
  detail: PayrollRunDetail;
  onClose: () => void;
}) {
  const retroQuery = useQuery(payrollRetroAdjustmentsQuery(detail.run.id));
  // Read for the whole run: a provisional line may sit on any page of the register.
  const settlementQuery = useQuery(payrollProvisionalSettlementQuery(detail.run.id));
  // The server says whether this run still takes adjustments.
  const editable = detail.can_record_retro === true;

  const [employee, setEmployee] = useState<{ id: string; label: string } | null>(null);
  const [search, setSearch] = useState("");
  const [query, setQuery] = useState("");
  useEffect(() => {
    const timer = setTimeout(() => setQuery(search.trim()), SEARCH_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [search]);
  const settled = query === search.trim();
  const people = useQuery({
    ...payrollRunQuery(detail.run.id, { q: query, limit: PEOPLE_LIMIT }),
    enabled: editable && Boolean(query) && settled,
    retry: false,
  });
  const found = settled
    ? (people.data?.lines ?? []).flatMap(line => line.employee_id
        ? [{ id: line.employee_id, label: line.employee_number ? `${line.employee_display_name} (${line.employee_number})` : line.employee_display_name }]
        : [])
    : [];
  // The chosen person stays listed while another search runs.
  const peopleOptions = [...new Map([...(employee ? [employee] : []), ...found].map(option => [option.id, option])).values()];
  const noMatch = Boolean(query) && settled && people.isSuccess && found.length === 0;

  const [kind, setKind] = useState<RetroKind>("RETRO");
  const [sourcePeriod, setSourcePeriod] = useState(detail.run.attribution_month ?? "");
  const [sourcePeriodEnd, setSourcePeriodEnd] = useState("");
  const [reason, setReason] = useState("");
  const [deltaBase, setDeltaBase] = useState("0");
  const [deltaOvertime, setDeltaOvertime] = useState("0");
  const [deltaOther, setDeltaOther] = useState("0");
  const [deltaNontaxable, setDeltaNontaxable] = useState("0");
  const [savedNotice, setSavedNotice] = useState(false);
  const [withdrawing, setWithdrawing] = useState<PayrollRetroAdjustment | null>(null);

  const request = retroRequest({
    employeeId: employee?.id ?? "",
    kind,
    sourcePeriod,
    sourcePeriodEnd,
    reason,
    base: deltaBase,
    overtime: deltaOvertime,
    otherTaxable: deltaOther,
    nontaxable: deltaNontaxable,
  });
  const body = editable ? (withdrawing ? withdrawRequest(withdrawing, reason) : request.body) : null;
  const deltaTyped = [deltaBase, deltaOvertime, deltaOther, deltaNontaxable].some(v => v.trim() !== "" && v.trim() !== "0");

  const cmd = useCommand({
    run: (input: NonNullable<typeof body>, key) => createPayrollRetroAdjustment(detail.run.id, input, key),
    invalidates: ["/api/v1/payroll"],
    awaitFirstRead: true,
    announce: () => t("payroll.retro.recorded"),
    onSuccess: () => {
      setReason("");
      setDeltaBase("0");
      setDeltaOvertime("0");
      setDeltaOther("0");
      setDeltaNontaxable("0");
      setWithdrawing(null);
      setSavedNotice(true);
    },
  });

  const items = retroQuery.data?.items ?? [];
  const unavailable = settlementQuery.data?.unavailable ?? [];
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
      dirty={Boolean(reason.trim()) || deltaTyped}
      notice={cmd.error ? <CommandError error={cmd.error} /> : undefined}
      onClose={onClose}
      blocked={
        body
          ? undefined
          : { reason: !editable ? t("payroll.retro.lockedStatus") : t(withdrawing ? "payroll.retro.withdrawNeedsReason" : "payroll.retro.missingFields") }
      }
      onSubmit={() => {
        if (body) cmd.mutate(body);
      }}
    >
      <RegisterSheetStack>
        {savedNotice && <Receipt state="recorded" message={t("payroll.retro.recorded")} />}
        <Banner tone={editable ? "info" : "warn"}>
          {t(!editable ? "payroll.retro.lockedStatus"
            : !withdrawing && kind === "PROVISIONAL_SETTLEMENT" ? "payroll.retro.settlementDerived"
            : "payroll.retro.recalcHint")}
        </Banner>
        <QueryState q={retroQuery}>
          {() => (
            <>
              <RetroTotals items={items} settlement={settlementQuery.data} />
              {items.length === 0 ? (
                <p className="muted t-sm">{t("payroll.retro.empty")}</p>
              ) : (
                <Table<PayrollRetroAdjustment>
                  label={t("payroll.retro.title")}
                  rows={items}
                  rowId={(row) => row.id}
                  columns={[
                    { header: t("payroll.retro.col.employee"), card: "title", rowHeader: true, cell: (row) => personLabel(row) },
                    { header: t("payroll.retro.kind"), card: "fact", cell: (row) => codeLabel(`payroll.retro.kind.${row.adjustment_kind}`) },
                    { header: t("payroll.retro.col.period"), card: "fact", cell: (row) => row.source_period_end && row.source_period_end !== row.source_period ? `${row.source_period} – ${row.source_period_end}` : row.source_period },
                    { header: t("payroll.retro.col.reason"), card: "fact", cell: (row) => row.reason },
                    { header: t("payroll.retro.col.delta"), card: "status", cell: (row) => <bdi className="num">{fmtWon(row.total_gross_delta_won)}</bdi> },
                    {
                      header: t("payroll.retro.col.state"),
                      card: "status",
                      cell: (row) => row.withdraws_adjustment_id
                        ? <Chip tone="neutral">{t("payroll.retro.withdrawal")}</Chip>
                        : row.withdrawn
                          ? <Chip tone="neutral">{t("payroll.retro.withdrawn")}</Chip>
                          : editable && (KINDS as readonly string[]).includes(row.adjustment_kind)
                            ? <Button size="sm" onClick={() => { setWithdrawing(row); setReason(""); }}>{t("payroll.retro.withdraw")}</Button>
                            : null,
                    },
                  ]}
                />
              )}
            </>
          )}
        </QueryState>
        {unavailable.length > 0 && (
          <UnavailableSettlements rows={unavailable} />
        )}
        {editable && withdrawing && (
          <>
            <Banner tone="warn">
              {t("payroll.retro.withdrawing", { person: personLabel(withdrawing), period: withdrawing.source_period, amount: fmtWon(withdrawing.total_gross_delta_won) })}
            </Banner>
            <Field label={t("payroll.retro.withdrawReason")} required>
              {(control) => (
                <TextInput {...control} value={reason} maxLength={240} onChange={(e) => setReason(e.target.value)} />
              )}
            </Field>
            <Button onClick={() => { setWithdrawing(null); setReason(""); }}>{t("payroll.retro.withdrawCancel")}</Button>
          </>
        )}
        {editable && !withdrawing && (
          <>
            <Field label={t("payroll.retro.employeeSearch")} required={false}>
              {(control) => (
                <TextInput {...control} type="search" value={search} placeholder={t("payroll.run.findPlaceholder")} onChange={(e) => setSearch(e.target.value)} />
              )}
            </Field>
            {people.isError && <CommandError read error={people.error} />}
            <Field label={t("payroll.retro.employee")} required>
              {(control) => (
                <SelectInput
                  {...control}
                  value={employee?.id ?? ""}
                  onChange={(e) => setEmployee(peopleOptions.find(option => option.id === e.target.value) ?? null)}
                >
                  <option value="" disabled>{t(noMatch ? "payroll.retro.employeeNone" : "payroll.retro.employeePlaceholder")}</option>
                  {peopleOptions.map((option) => (
                    <option key={option.id} value={option.id}>{option.label}</option>
                  ))}
                </SelectInput>
              )}
            </Field>
            <Field label={t("payroll.retro.kind")} required>
              {(control) => (
                <SelectInput {...control} value={kind} onChange={(e) => setKind(e.target.value as RetroKind)}>
                  {KINDS.map((option) => <option key={option} value={option}>{t(`payroll.retro.kind.${option}`)}</option>)}
                </SelectInput>
              )}
            </Field>
            <Field label={t("payroll.retro.sourcePeriod")} required>
              {(control) => (
                <TextInput {...control} value={sourcePeriod} placeholder="2026-09" maxLength={7} onChange={(e) => setSourcePeriod(e.target.value)} />
              )}
            </Field>
            {kind === "RETRO" && !withdrawing && (
              <Field label={t("payroll.retro.sourcePeriodEnd")} required>
                {(control) => (
                  <TextInput {...control} value={sourcePeriodEnd} placeholder="2026-09" maxLength={7} onChange={(e) => setSourcePeriodEnd(e.target.value)} />
                )}
              </Field>
            )}
            <Field label={t("payroll.retro.reason")} required>
              {(control) => (
                <TextInput {...control} value={reason} placeholder={t("payroll.retro.reasonPlaceholder")} maxLength={240} onChange={(e) => setReason(e.target.value)} />
              )}
            </Field>
            {kind !== "PROVISIONAL_SETTLEMENT" && (
            <>
            <div className="row">
              <Field label={t("payroll.retro.deltaBase")} required={false}>
                {(control) => <TextInput {...control} inputMode="text" pattern="-?[0-9,]*" value={deltaBase} onChange={(e) => setDeltaBase(e.target.value)} />}
              </Field>
              <Field label={t("payroll.retro.deltaOvertime")} required={false}>
                {(control) => <TextInput {...control} inputMode="text" pattern="-?[0-9,]*" value={deltaOvertime} onChange={(e) => setDeltaOvertime(e.target.value)} />}
              </Field>
            </div>
            <div className="row">
              <Field label={t("payroll.retro.deltaTaxable")} required={false}>
                {(control) => <TextInput {...control} inputMode="text" pattern="-?[0-9,]*" value={deltaOther} onChange={(e) => setDeltaOther(e.target.value)} />}
              </Field>
              <Field label={t("payroll.retro.deltaNontaxable")} required={false}>
                {(control) => <TextInput {...control} inputMode="text" pattern="-?[0-9,]*" value={deltaNontaxable} onChange={(e) => setDeltaNontaxable(e.target.value)} />}
              </Field>
            </div>
            <KeyValue
              readOnly
              items={[{
                key: "gross",
                label: t("payroll.retro.grossPreview"),
                value: request.grossWon === null ? "—" : <bdi className="num">{fmtWon(request.grossWon)}</bdi>,
              }]}
            />
            </>
            )}
          </>
        )}
      </RegisterSheetStack>
    </Composer>
  );
}
