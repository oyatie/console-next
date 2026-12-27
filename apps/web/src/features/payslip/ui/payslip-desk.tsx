// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { Link } from "@tanstack/react-router";
import { Download } from "lucide-react";
import { t } from "@console/i18n";
import { fmtMonth, fmtNumber } from "@console/i18n/format";
import { Banner } from "../../../ui/banner/banner";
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
import { issuedOn, payslipOfYear, payslipRow, payslipYearRows, payslipYearSteps } from "../domain/payslip-year";
import { AnnualReview } from "./annual-withholding";
import { PayslipPreview } from "./payslip-preview";
import { PayslipYearTable } from "./payslip-year-table";
import type { PayslipState } from "./use-payslip";

/** A year of my payslips on a desktop: the month's totals, the year's register, and the chosen payslip under it. */
export function PayslipDesk({ c }: { c: PayslipState }) {
  const { items, active, month, pay } = c;
  const [annualOpen, setAnnualOpen] = useState(false);
  const row = active ? payslipRow(active) : null;
  const year = row?.year ?? month?.slice(0, 4) ?? null;
  const rows = year ? payslipYearRows(items, year) : [];
  const steps = year ? payslipYearSteps(items, year) : null;
  const monthName = month ? fmtMonth(month, "name") : "";
  // The list may stop short of its oldest year; that year's totals would leave payslips out.
  const whole = !c.listQuery.data?.next_cursor || Boolean(steps?.earlier);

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
              variant="boxed"
              showCurrent={false}
              value={year}
              label={t("payslip.annual.year")}
              min={steps?.oldestYear ?? year}
              max={steps?.newestYear ?? year}
              onChange={next => {
                const doc = payslipOfYear(items, year, next);
                if (doc) select(doc);
              }}
            />
            <Check checked={c.hidden} onChange={c.setHidden}>{t("payslip.desk.hide")}</Check>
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
                { key: "work", label: t("payslip.context.work"), value: days(row.workDays) },
                { key: "gross", label: t("payslip.grossTotal"), value: pay(row.grossWon, true) },
                { key: "deductions", label: t("payslip.deductionsMinus"), value: pay(row.deductionsWon, true) },
                { key: "net", label: t("payslip.desk.net"), value: pay(row.netWon, true) },
              ]}
            />
          }
        />
      ) : null}
      blockers={c.unsaved ? <Banner tone="danger" live="assertive" title={c.unsaved} /> : null}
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
      preview={active ? <PayslipPreview c={c} /> : items.length > 0 ? (
        <EmptyState
          title={t("payslip.monthEmpty.title", { month: month ? fmtMonth(month) : "" })}
          reason={null}
          actions={latest && <Button onClick={() => select(latest)}>{t("payslip.monthEmpty.latest")}</Button>}
        />
      ) : null}
      statusSegments={rows.length > 0 && year && whole ? [{ id: "issued", tone: "strong", content: t("payslip.desk.issuedYear", { year, count: rows.length }) }] : null}
      overlays={
        <Dialog open={annualOpen} title={t("payslip.desk.annual")} onClose={() => setAnnualOpen(false)} size="sm">
          {annualOpen && year && <AnnualReview items={items} initialYear={year} pay={pay} onSelect={select} />}
          <div className="form__actions"><Button onClick={() => setAnnualOpen(false)}>{t("payslip.past.close")}</Button></div>
        </Dialog>
      }
    />
  );
}
