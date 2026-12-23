// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { Download } from "lucide-react";
import { t } from "@console/i18n";
import { fmtMonth, fmtNumber } from "@console/i18n/format";
import { Button, Check } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { EmptyState } from "../../../ui/empty-state";
import { StatRow } from "../../../ui/key-value/key-value";
import { RegisterTotals } from "../../../ui/patterns/register-totals";
import { RegisterTotalsStrip } from "../../../ui/patterns/register-totals-parts";
import { PeriodStepper } from "../../../ui/period-stepper/period-stepper";
import { StepLine } from "../../../ui/step-line/step-line";
import type { InboxDocSummary } from "../api";
import { formatShortMonthDay } from "../domain/payslip";
import { issuedOn, payslipRow, payslipYearRows, payslipYearSteps } from "../domain/payslip-year";
import { AnnualReview } from "./annual-withholding";
import { PayslipPreview } from "./payslip-preview";
import { PayslipYearTable } from "./payslip-year-table";
import type { PayslipState } from "./use-payslip";

const HIDE_PAY_KEY = "console.hidePay";
/** The reader's choice on this device to keep amounts off the screen. */
function useHiddenPay() {
  const [hidden, setHidden] = useState(() => {
    try { return localStorage.getItem(HIDE_PAY_KEY) === "on"; } catch { return false; }
  });
  return [hidden, (on: boolean) => {
    setHidden(on);
    try { if (on) localStorage.setItem(HIDE_PAY_KEY, "on"); else localStorage.removeItem(HIDE_PAY_KEY); } catch { /* the choice lasts until the page closes */ }
  }] as const;
}

const MASK = "•••••";
/** An amount as shown: a dash where the payslip states none, dots while amounts are hidden. */
export type ShowPay = (won: number | null, unit?: boolean) => ReactNode;

/** A year of my payslips on a desktop: the month's totals, the year's register, and the chosen payslip under it. */
export function PayslipDesk({ c }: { c: PayslipState }) {
  const { items, active, month } = c;
  const [hidden, setHidden] = useHiddenPay();
  const [annualOpen, setAnnualOpen] = useState(false);
  const year = month?.slice(0, 4) ?? null;
  const rows = year ? payslipYearRows(items, year) : [];
  const steps = year ? payslipYearSteps(items, year) : null;
  const row = active ? payslipRow(active) : null;
  const monthName = month ? fmtMonth(month, "name") : "";
  // The list may stop short of its oldest year; that year's totals would leave payslips out.
  const whole = !c.listQuery.data?.next_cursor || Boolean(steps?.earlier);

  const pay: ShowPay = (won, unit) =>
    won === null ? "—"
      : hidden ? <><span aria-hidden="true">{MASK}</span><span className="sr-only">{t("payslip.desk.hidden")}</span></>
      : unit ? t("payslip.netAmount", { amount: fmtNumber(won) }) : fmtNumber(won);
  const days = (value: number | null) => (value === null ? "—" : t("payslip.context.days", { days: fmtNumber(value) }));

  const select = (doc: InboxDocSummary) => {
    setAnnualOpen(false);
    c.selectDoc(doc);
  };
  const latest = items[0];

  return (
    <RegisterTotals
      q={c.listQuery}
      head={{
        title: t("payslip.title"),
        titleId: "payslip-title",
        filters: year && items.length > 0 ? (
          <>
            <PeriodStepper
              unit="year"
              showCurrent={false}
              value={year}
              label={t("payslip.annual.year")}
              disablePrev={!steps?.earlier}
              disableNext={!steps?.later}
              onChange={next => {
                const doc = next < year ? steps?.earlier : steps?.later;
                if (doc) select(doc);
              }}
            />
            <Check checked={hidden} onChange={setHidden}>{t("payslip.desk.hide")}</Check>
          </>
        ) : undefined,
        tools: items.length > 0 ? (
          <>
            {month && <Link to="/me/attendance" search={{ month }}>{t("payslip.desk.attendance", { month: monthName })}</Link>}
            <Button onClick={() => setAnnualOpen(true)}>{t("payslip.desk.annual")}</Button>
          </>
        ) : undefined,
        primary: active
          ? {
              id: "save-pdf",
              label: t("payslip.desk.savePdf", { month: monthName }),
              icon: <Download size={14} aria-hidden="true" />,
              disabled: !c.canSavePdf,
              onAction: () => c.savePdf(),
            }
          : undefined,
      }}
      totals={row ? (
        <RegisterTotalsStrip
          stageLabel={t("payslip.desk.month", { month: fmtMonth(row.month) })}
          stageRail={
            <StepLine
              label={t("payslip.desk.steps")}
              steps={[
                { key: "paid", state: "done", label: t("payslip.desk.paid", { date: formatShortMonthDay(row.payDate) ?? "" }) },
                { key: "issued", state: "done", label: t("payslip.desk.issued", { date: issuedOn(row.doc).slice(5) }) },
              ]}
            />
          }
          stats={
            <StatRow
              label={t("payslip.statsLabel")}
              items={[
                { key: "work", label: t("payslip.desk.work"), value: `${days(row.workDays)} · ${days(row.leaveUsed)}` },
                { key: "gross", label: t("payslip.grossTotal"), value: pay(row.grossWon, true) },
                { key: "deductions", label: t("payslip.deductionsMinus"), value: pay(row.deductionsWon, true) },
                { key: "net", label: t("payslip.desk.net"), value: pay(row.netWon, true) },
              ]}
            />
          }
        />
      ) : null}
      register={
        items.length === 0 ? (
          <EmptyState title={t("payslip.empty.title")} reason={t("payslip.empty.reason")} />
        ) : rows.length > 0 && year ? (
          <PayslipYearTable
            year={year}
            rows={rows}
            whole={whole}
            selectedId={active?.id}
            pay={pay}
            days={days}
            onSelect={id => {
              const doc = items.find(item => item.id === id);
              if (doc && doc.id !== active?.id) select(doc);
            }}
            onSavePdf={c.savePdf}
          />
        ) : null
      }
      preview={active ? <PayslipPreview c={c} pay={pay} days={days} /> : items.length > 0 ? (
        <EmptyState
          title={t("payslip.monthEmpty.title", { month: month ? fmtMonth(month) : "" })}
          reason={null}
          actions={latest && <Button onClick={() => select(latest)}>{t("payslip.monthEmpty.latest")}</Button>}
        />
      ) : null}
      statusSegments={rows.length > 0 && year ? [{ id: "issued", tone: "strong", content: t("payslip.desk.issuedYear", { year, count: rows.length }) }] : null}
      overlays={
        <Dialog open={annualOpen} title={t("payslip.desk.annual")} onClose={() => setAnnualOpen(false)} size="sm">
          {annualOpen && year && <AnnualReview items={items} initialYear={year} onSelect={select} />}
          <div className="form__actions"><Button onClick={() => setAnnualOpen(false)}>{t("payslip.past.close")}</Button></div>
        </Dialog>
      }
    />
  );
}
