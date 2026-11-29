// SPDX-License-Identifier: LicenseRef-Proprietary
import { Toolbar } from "../../../ui/toolbar/toolbar";
import { valueOf } from "../domain/fields";
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime, fmtKrw } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { KeyValue } from "../../../ui/key-value/key-value";
import { QueryState } from "../../../lib/react/query-state";
import { Receipt } from "../../../ui/receipt/receipt";
import { appendCost, computeQuote, costsQuery, ledgerQuery, quoteQuery, saveQuote, type Config } from "../api/costs";
import type { Asset } from "../api/registry";
import type { InputField, Values } from "../domain/fields";
import { EquipmentCommand } from "./command-sheet";
import { options } from "../present";
import { useEquipmentPermissions } from "./use-permissions";
const rates = [
  "residual_rate_bps",
  "declining_balance_rate_bps",
  "management_fee_rate_bps",
  "profit_rate_bps",
] as const;
const money = (value: number) => fmtKrw(String(value));
const configFields = (): InputField[] => [
  { key: "depreciation_method", kind: "select", options: options(["STRAIGHT_LINE", "DECLINING_BALANCE"]) },
  { key: "useful_life_months", kind: "number", min: 1, max: 2147483647 },
  ...rates.map((key) => ({ key, kind: "number" as const, min: 0, max: 10000 })),
  { key: "floor_negative_quote_residual", kind: "select", options: options(["YES", "NO"]) },
  { key: "executive_approval_threshold_won", kind: "number" },
];
function config(v: Values): Config {
  return {
    depreciation_method: v.depreciation_method === "STRAIGHT_LINE" ? "STRAIGHT_LINE" : "DECLINING_BALANCE",
    useful_life_months: Number(v.useful_life_months),
    residual_rate_bps: Number(v.residual_rate_bps),
    declining_balance_rate_bps: Number(v.declining_balance_rate_bps),
    management_fee_rate_bps: Number(v.management_fee_rate_bps),
    profit_rate_bps: Number(v.profit_rate_bps),
    floor_negative_quote_residual: v.floor_negative_quote_residual === "YES",
    executive_approval_threshold_won: Number(v.executive_approval_threshold_won),
  };
}
export function Costs({ row }: { row: Asset }) {
  const { can } = useEquipmentPermissions();
  const id = row.equipment_id,
    branch = row.branch_id;
  const read = can("equipment_cost_ledger_read", branch),
    write = can("equipment_cost_ledger_write", branch),
    quotes = can("rental_quote_manage", branch);
  const ledger = useQuery({ ...ledgerQuery(id), enabled: read });
  const costs = useQuery({ ...costsQuery(id), enabled: read });
  const [action, edit] = useState<"cost" | "compute" | "quote">();
  const [receipt, saved] = useState("");
  const [assumptions, reuse] = useState<Values>({});
  const [calc, computed] = useState<Awaited<ReturnType<typeof computeQuote>>>();
  const [reference, setReference] = useState("");
  const [quoteId, openQuote] = useState("");
  const quote = useQuery({ ...quoteQuery(quoteId), enabled: quotes && !!quoteId });
  return (
    <>
      <Toolbar>
        {write && <Button onClick={() => edit("cost")}>{t("equipment.command.cost")}</Button>}
        {quotes && (
          <>
            <Button onClick={() => edit("compute")}>{t("equipment.command.compute")}</Button>
            <Button onClick={() => edit("quote")}>{t("equipment.command.quote")}</Button>
          </>
        )}
      </Toolbar>
      {read && (
        <>
          <QueryState q={costs}>
            {(s) => (
              <KeyValue
                items={(
                  [
                    "maintenance_total_won",
                    "manual_total_won",
                    "purchase_total_won",
                    "residual_value_won",
                    "tco_won",
                  ] as const
                ).map((key) => ({ key, label: t(`equipment.field.${key}`), value: money(s[key]) }))}
              />
            )}
          </QueryState>
          <QueryState q={ledger}>
            {(l) => (
              <ol>
                {l.map((e) => (
                  <li key={e.id}>
                    {fmtDateTime(e.entry_at)} · {money(e.amount_won)} · {e.memo}
                  </li>
                ))}
              </ol>
            )}
          </QueryState>
        </>
      )}
      {receipt && <Receipt state="recorded" message={receipt} />}
      {calc && <QuoteResult result={calc} />}
      {quotes && (
        <>
          <Field label={t("equipment.field.quoteId")} required={false}>
            {(p) => <TextInput {...p} value={reference} onChange={(e) => setReference(e.target.value)} />}
          </Field>
          <Button disabled={!reference.trim()} onClick={() => openQuote(reference.trim())}>
            {t("equipment.openSavedQuote")}
          </Button>
          {quoteId && (
            <QueryState q={quote}>
              {(data) =>
                data.equipment_id === id ? (
                  <QuoteResult result={data} />
                ) : (
                  <p role="status">{t("equipment.otherAsset")}</p>
                )
              }
            </QueryState>
          )}
        </>
      )}
      {action && (
        <EquipmentCommand
          key={action}
          title={t(`equipment.command.${action}`)}
          subject={row.equipment_no}
          action={{ kind: "equipmentRecord", mode: action === "compute" ? "calculate" : "record" }}
          fields={[
            ...(action === "cost"
              ? [
                  { key: "amount_won", kind: "number" as const },
                  { key: "memo", length: 1000 },
                ]
              : action === "compute"
                ? ["acquisition_value_won", "current_residual_value_won", "cumulative_repair_cost_won"].map((key) => ({
                    key,
                    kind: "number" as const,
                  }))
                : []),
            ...configFields(),
          ]}
          initial={assumptions}
          close={() => edit(undefined)}
          run={async (v, k) => {
            const c = config(v);
            if (action === "cost") {
              await appendCost(
                id,
                { branch_id: branch, amount_won: Number(v.amount_won), memo: valueOf(v, "memo"), config: c },
                k,
              );
              return { v };
            }
            if (action === "compute") {
              const result = await computeQuote({
                branch_id: branch,
                acquisition_value_won: Number(v.acquisition_value_won),
                current_residual_value_won: Number(v.current_residual_value_won),
                cumulative_repair_cost_won: Number(v.cumulative_repair_cost_won),
                config: c,
              });
              return { v, result };
            }
            const result = await saveQuote({ branch_id: branch, equipment_id: id, config: c }, k);
            return { v, id: result.id };
          }}
          done={(out) => {
            reuse(out.v);
            edit(undefined);
            if (out.result) {
              computed(out.result);
              saved("");
            } else if (out.id) {
              openQuote(out.id);
              setReference(out.id);
              saved(t("equipment.recorded", { name: out.id }));
            } else saved(t("equipment.recorded", { name: row.equipment_no }));
          }}
        />
      )}
    </>
  );
}
function QuoteResult({ result }: { result: Awaited<ReturnType<typeof computeQuote>> }) {
  return (
    <KeyValue
      items={[
        ...result.lines.map((line) => ({ key: line.code, label: line.label, value: money(line.amount) })),
        { key: "monthly", label: t("equipment.monthlyTotal"), value: money(result.monthly_total) },
      ]}
    />
  );
}
