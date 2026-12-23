// SPDX-License-Identifier: LicenseRef-Proprietary
import { useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { get } from "../../../lib/query";
import { Link } from "@tanstack/react-router";
import type { components, paths } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Field, TextInput } from "../../../ui/field/field";
import { submitExitPaymentRun } from "../api";

type Deadline = components["schemas"]["ExitSettlementDeadline"];
type Statement = paths["/api/v1/hr/exit-cases/{id}/payment-runs"]["post"]["requestBody"]["content"]["application/json"];
const moneyFields = ["gross_entitlement_won","prior_gross_won","prior_net_won","deductions_won","net_won"] as const;
const refs = ["statutory_ref","statement_evidence_id","destination_evidence_id"] as const;
const uuid = /^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i;

function EvidenceReference({ label, value, change }: { label:string; value:string; change:(value:string)=>void }) {
  const list=useId();
  const term=value.trim();
  const hints=useQuery({
    ...get("/api/v1/evidence/objects", {params:{query:{q:term,admissibility_status:"ADMISSIBLE",limit:15}}}),
    enabled:term.length>=2 && !uuid.test(term), retry:false,
  });
  return <Field label={label} required>{ctl=><>
    <TextInput {...ctl} list={list} value={value} onChange={e=>change(e.target.value)} />
    <datalist id={list}>{hints.data?.items.map(item=><option key={item.id} value={item.id}>{item.code} · {item.title}</option>)}</datalist>
  </>}</Field>;
}

export function ExitPaymentStatement({ caseId, row }: { caseId: string; row: Deadline }) {
  const [open, setOpen] = useState(false);
  const [form, setForm] = useState<Record<string,string>>({});
  const command = useCommand({
    run: (statement: Statement) => submitExitPaymentRun(caseId, statement),
    invalidates: ["/api/v1/hr/exit-cases", "/api/v1/payroll/runs"],
    awaitFirstRead: true,
    onSuccess: () => { setOpen(false); setForm({}); },
  });
  const numbers = {
    gross_entitlement_won: Number(form.gross_entitlement_won), prior_gross_won: Number(form.prior_gross_won),
    prior_net_won: Number(form.prior_net_won), deductions_won: Number(form.deductions_won), net_won: Number(form.net_won),
  };
  const balanced = moneyFields.every(key => /^\d+$/.test(form[key] ?? "") && Number.isSafeInteger(numbers[key]))
    && numbers.prior_net_won <= numbers.prior_gross_won && numbers.net_won > 0
    && numbers.gross_entitlement_won - numbers.prior_gross_won - numbers.deductions_won === numbers.net_won;
  const ready = balanced && Boolean(form.statutory_ref?.trim()) && uuid.test(form.statement_evidence_id ?? "") && uuid.test(form.destination_evidence_id ?? "");
  const payDate = row.planned_pay_date;
  const refusal = <CommandError error={command.error} />;
  return <>
    {row.payment_run_id && <Link to="/payroll/runs/$id" params={{ id: row.payment_run_id }}>{t("exit.paymentRun.open")}</Link>}
    {row.disbursement_status && t(`payrollRun.disbursement.status.${row.disbursement_status}`)}
    {row.paid_attested_at && <time dateTime={row.paid_attested_at}>{fmtDateTime(row.paid_attested_at)}</time>}
    {/* A refusal re-reads the case, which can take the form away; what was refused still shows. */}
    {!(row.can_submit_run && payDate) ? open && refusal : (!open ? <Button size="sm" onClick={() => setOpen(true)}>{t("exit.paymentRun.prepare")}</Button> :
      <fieldset disabled={command.isPending}>
        <legend>{t("exit.paymentRun.statement")}</legend>
        {[...moneyFields,...refs].map(key => key === "statement_evidence_id" || key === "destination_evidence_id"
          ? <EvidenceReference key={key} label={t(`exit.paymentRun.${key}`)} value={form[key] ?? ""} change={value=>setForm({...form,[key]:value})} />
          : <Field key={key} label={t(`exit.paymentRun.${key}`)} required>
          {ctl => <TextInput {...ctl} value={form[key] ?? ""} inputMode={moneyFields.some(k=>k===key) ? "numeric" : "text"}
            onChange={e=>setForm({...form,[key]:e.target.value})} />}
        </Field>)}
        {refusal}
        <Button size="sm" disabled={!ready || command.isPending} onClick={()=>{
          if (ready) command.mutate({kind:row.kind,planned_pay_date:payDate,gross_entitlement_won:numbers.gross_entitlement_won,
            prior_gross_won:numbers.prior_gross_won,prior_net_won:numbers.prior_net_won,deductions_won:numbers.deductions_won,net_won:numbers.net_won,
            statutory_ref:form.statutory_ref ?? "",statement_evidence_id:form.statement_evidence_id ?? "",destination_evidence_id:form.destination_evidence_id ?? ""});
        }}>{t("exit.paymentRun.submit")}</Button>
        <Button variant="ghost" size="sm" onClick={()=>setOpen(false)}>{t("exit.paymentTiming.cancel")}</Button>
      </fieldset>)}
  </>;
}
