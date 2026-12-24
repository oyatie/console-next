// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { fmtMonth, fmtNumber } from "@console/i18n/format";
import { todayKst } from "../../../lib/pure/today";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { PeriodStepper } from "../../../ui/period-stepper/period-stepper";
import type { ShowPay } from "./hidden-pay";
import { myAnnualWithholdingQuery, type InboxDocSummary } from "../api";
import { payslipMonth } from "../domain/payslip";
import s from "./payslip-page.module.css";

type History = {
  pay: ShowPay;
  items: readonly InboxDocSummary[];
  onSelect: (item: InboxDocSummary) => void;
};

function Amounts({ values, pay }: { values: components["schemas"]["IssuedWithholdingAmounts"]; pay: ShowPay }) {
  const won = (value: number) => <bdi className="num">{pay(value, true)}</bdi>;
  return (
    <KeyValue density="dense" columns={1} items={[
      { key: "gross", label: t("payslip.grossTotal"), value: won(values.gross_won) },
      { key: "income", label: t("payslip.deduction.INCOME_TAX"), value: won(values.income_tax_won) },
      { key: "local", label: t("payslip.deduction.LOCAL_INCOME_TAX"), value: won(values.local_income_tax_won) },
    ]} />
  );
}

export function AnnualReview({ initialYear, items, pay, onSelect }: History & { initialYear: string }) {
  const [year, setYear] = useState(initialYear);
  const query = useQuery({
    ...myAnnualWithholdingQuery(Number(year)),
    gcTime: 0,
    refetchOnMount: "always",
    placeholderData: undefined,
  });

  return (
    <div className={s.annual}>
      <PeriodStepper unit="year" label={t("payslip.annual.year")} value={year} onChange={setYear}
        disablePrev={Number(year) <= 1000} disableNext={Number(year) >= 9998} />
      <QueryState q={query} compact>
        {data => {
          if (data.year !== Number(year)) {
            return <EmptyState alert compact title={t("payslip.annual.mismatch")} reason={null} />;
          }
          if (data.unresolved_count > 0) {
            return (
              <EmptyState alert compact
                title={t("payslip.annual.partial", { count: fmtNumber(data.unresolved_count) })}
                reason={t("payslip.annual.recover")} />
            );
          }
          if (!data.employers.length) {
            return <EmptyState compact title={t("payslip.annual.empty")} reason={t("payslip.annual.choose")} />;
          }
          return (
            <>
              <h2 className="t-sm muted">{t("payslip.annual.scope")}</h2>
              {data.employers.map(employer => (
                <section key={employer.legal_entity_id}>
                  <h3 className="t-strong"><bdi>{employer.company ?? t("payslip.annual.unnamed")}</bdi></h3>
                  <Amounts values={employer.amounts} pay={pay} />
                  <details>
                    <summary className={buttonClass("secondary")}>{t("payslip.annual.receipts", { count: fmtNumber(employer.receipts.length) })}</summary>
                    <ul className="list-divided">
                      {employer.receipts.map(receipt => {
                        const item = items.find(doc => doc.id === receipt.document_id);
                        return (
                          <li key={receipt.document_id}>
                            <bdi className="t-sm t-strong">
                              {t("payslip.annual.receipt", {
                                month: fmtMonth(receipt.month), version: fmtNumber(receipt.calculation_version),
                              })}
                            </bdi>
                            <Amounts values={receipt.amounts} pay={pay} />
                            {item && (
                              <Button variant="ghost" block onClick={() => onSelect(item)}>
                                {t("payslip.annual.view")}
                              </Button>
                            )}
                          </li>
                        );
                      })}
                    </ul>
                  </details>
                </section>
              ))}
            </>
          );
        }}
      </QueryState>
    </div>
  );
}

/** Fetch the whole year only on request. Inbox pagination affects links, never the arithmetic. */
export function AnnualWithholding({ items, activeId, pay, onSelect }: History & { activeId: string | null }) {
  const [expanded, setExpanded] = useState(false);
  const selected = items.find(item => item.id === activeId) ?? items[0];
  const year = selected && payslipMonth(selected)?.slice(0, 4);
  const initialYear = year && Number(year) >= 1000 && Number(year) <= 9998 ? year : todayKst().slice(0, 4);
  return (
    <>
      <Button variant="secondary" block aria-expanded={expanded} onClick={() => setExpanded(!expanded)}>
        {expanded ? t("payslip.annual.hide") : t("payslip.annual.open")}
      </Button>
      {expanded && <AnnualReview items={items} initialYear={initialYear} pay={pay} onSelect={onSelect} />}
    </>
  );
}
