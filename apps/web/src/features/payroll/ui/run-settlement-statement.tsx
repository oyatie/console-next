// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { Fragment } from "react";

const money = ["gross_entitlement_won","prior_gross_won","prior_net_won","deductions_won","net_won"] as const;
const refs = ["statutory_ref","statement_evidence_id","destination_evidence_id"] as const;
export function RunSettlementStatement({ summary }: { summary: unknown }) {
  const value = summary && typeof summary === "object" && "exit_payment_statement" in summary ? summary.exit_payment_statement : null;
  if (!value || typeof value !== "object") return null;
  const data = value as Record<string,unknown>;
  const items = [
    ...money.flatMap(key => typeof data[key] === "number" ? [{key,label:t(`exit.paymentRun.${key}`),value:fmtNumber(data[key])}] : []),
    ...refs.flatMap(key => typeof data[key] === "string" ? [{key,label:t(`exit.paymentRun.${key}`),value:data[key]}] : []),
  ];
  return <section aria-label={t("exit.paymentRun.statement")}>
    <h3>{t("exit.paymentRun.statement")}</h3><dl className="kv">{items.map(item => <Fragment key={item.key}><dt>{item.label}</dt><dd>{item.value}</dd></Fragment>)}</dl>
    {typeof data.case_id === "string" && <Link to="/people/exits/$id" params={{id:data.case_id}}>{t("exit.paymentRun.case")}</Link>}
  </section>;
}
