// SPDX-License-Identifier: LicenseRef-Proprietary
import { useRef, useState } from "react";
import { Download, History } from "lucide-react";
import { t } from "@console/i18n";
import { fmtMonth, fmtNumber } from "@console/i18n/format";
import { useFormerUntil } from "../../../lib/react/former";
import { QueryState } from "../../../lib/react/query-state";
import { ReadReference } from "../../../lib/react/read-reference";
import { useIsDesktop } from "../../../lib/react/use-desktop";
import { readFailureText } from "../../../lib/refusal";
import { Button } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import { StatRow } from "../../../ui/key-value/key-value";
import { Ledger } from "../../../ui/ledger/ledger";
import { PhoneStatement } from "../../../ui/patterns/phone-statement";
import { PeriodStepper } from "../../../ui/period-stepper/period-stepper";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import type { InboxDocSummary } from "../api";
import { formatShortMonthDay, stepBoundaries } from "../domain/payslip";
import { presentContextStats, presentDeductionRows, presentEarningRows, presentSummaryStats } from "../present";
import { PastPayslipsDialog } from "./past-payslips-dialog";
import { PayslipDesk } from "./payslip-desk";
import { usePayslip, type PayslipState } from "./use-payslip";
import s from "./payslip-page.module.css";

/** My issued payslips (`/payslips`): the year's register on a desktop, one month's statement (`P13`) below it. The
 * register leads on to the attendance and the year's tax, which somebody who has left cannot open: they get the statement. */
export function PayslipPage() {
  const c = usePayslip();
  const former = useFormerUntil();
  return useIsDesktop() && !former ? <PayslipDesk c={c} /> : <PayslipStatement c={c} />;
}

function PayslipStatement({ c }: { c: PayslipState }) {
  const { listQuery, items, active, month, detailQuery, payload: displayPayload, pay, payLine } = c;
  const [historyOpen, setHistoryOpen] = useState(false);
  const hero = useRef<HTMLDivElement>(null);
  const { disablePrev, disableNext, latestDoc } = stepBoundaries(month, items);
  const activePayDate = formatShortMonthDay(active?.payslip_meta?.pay_date ?? displayPayload?.payDate);

  const selectDoc = (doc: InboxDocSummary) => {
    setHistoryOpen(false);
    c.selectDoc(doc);
  };

  const periodControl =
    items.length > 0 && month ? (
      <PeriodStepper
        unit="month"
        variant="plain"
        showCurrent={false}
        value={month}
        disablePrev={disablePrev}
        disableNext={disableNext}
        label={t("payslip.period.label")}
        onChange={c.selectMonth}
      />
    ) : undefined;

  const periodMeta = activePayDate ? (
    <>
      {t("payslip.payDateLabel")} <strong className="t-ink t-strong num">{activePayDate}</strong>
    </>
  ) : undefined;

  const emptyListView = (
    <EmptyState title={t("payslip.empty.title")} reason={t("payslip.empty.reason")} />
  );

  const monthEmptyView = (
    <EmptyState
      title={t("payslip.monthEmpty.title", { month: month ? fmtMonth(month) : "" })}
      reason={t("payslip.monthEmpty.reason")}
      actions={
        latestDoc ? (
          <Button variant="primary" onClick={() => selectDoc(latestDoc)}>
            {t("payslip.monthEmpty.latest")}
          </Button>
        ) : undefined
      }
    />
  );

  const detailUnavailable = (
    <EmptyState title={t("payslip.detail.unavailable")} reason={null} />
  );

  const heroContent =
    items.length === 0 ? (
      emptyListView
    ) : !active ? (
      monthEmptyView
    ) : (
      <QueryState
        q={detailQuery}
        loading={<Skeleton bones={["short", "title"]} label={t("common.loading")} />}
        denied={
          <EmptyState
            title={t("common.denied.panel")}
            reason={detailQuery.error ? readFailureText(detailQuery.error) : null}
            meta={<ReadReference error={detailQuery.error} />}
          />
        }
      >
        {() =>
          displayPayload ? (
            <>
              <div className="t-xs muted">{t("payslip.netPay")}</div>
              <div className="t-2xl t-strong num">
                {pay(displayPayload.netWon, true)}
              </div>
            </>
          ) : (
            detailUnavailable
          )
        }
      </QueryState>
    );

  // The past payslips keep their amounts hidden too, so the way back stays where no breakdown shows. Pressing it
  // takes it away: focus stays on what it uncovered.
  const showAmounts = () => {
    c.setHidden(false);
    hero.current?.focus();
  };

  const contextItems = displayPayload ? presentContextStats(displayPayload) : [];

  const actionButtons =
    items.length > 0 ? (
      <>
        <Button
          variant="primary"
          size="lg"
          disabled={!c.canSavePdf}
          onClick={() => c.savePdf()}
        >
          <Download size={16} aria-hidden="true" />
          {t("payslip.action.savePdf")}
        </Button>
        <Button
          variant="secondary"
          size="lg"
          onClick={() => setHistoryOpen(true)}
        >
          <History size={16} aria-hidden="true" />
          {t("payslip.action.past")}
        </Button>
      </>
    ) : undefined;

  const historyOverlay = (
    <PastPayslipsDialog
      open={historyOpen}
      items={items}
      activeId={active?.id ?? null}
      pay={pay}
      onSelect={selectDoc}
      onClose={() => setHistoryOpen(false)}
    />
  );

  return (
    <PhoneStatement
      q={listQuery}
      head={{ title: t("payslip.title"), titleId: "payslip-title" }}
      period={periodControl}
      periodMeta={periodMeta}
      hero={
        <div ref={hero} tabIndex={-1} className={s.heroWrap}>
          {heroContent}
          {c.hidden && items.length > 0 && <Button size="sm" onClick={showAmounts}>{t("payslip.desk.show")}</Button>}
        </div>
      }
      stats={
        displayPayload ? (
          <StatRow items={presentSummaryStats(displayPayload, pay)} label={t("payslip.statsLabel")} />
        ) : undefined
      }
      ledgers={
        displayPayload ? (
          <>
            <Ledger
              title={t("payslip.earnings")}
              unit={t("payslip.unitWon")}
              headerSurface="muted"
              detailLayout="inline"
              rows={presentEarningRows(displayPayload).map(payLine)}
              totals={[
                payLine({
                  key: "gross",
                  label: t("payslip.grossTotal"),
                  amount: fmtNumber(displayPayload.grossWon),
                  numericValue: displayPayload.grossWon,
                  kind: "total" as const,
                }),
              ]}
            />
            <Ledger
              title={t("payslip.deductions")}
              unit={t("payslip.unitWon")}
              headerSurface="muted"
              detailLayout="inline"
              rows={presentDeductionRows(displayPayload).map(payLine)}
              empty={t("payslip.deductionsEmpty")}
              totals={[
                payLine({
                  key: "deductions",
                  label: t("payslip.deductionsTotal"),
                  amount: fmtNumber(displayPayload.totalDeductionsWon),
                  numericValue: displayPayload.totalDeductionsWon,
                  kind: "total" as const,
                }),
              ]}
            />
          </>
        ) : null
      }
      contextStats={
        contextItems.length > 0 ? (
          <StatRow items={contextItems} label={t("payslip.context.label")} />
        ) : undefined
      }
      actions={actionButtons}
      overlays={historyOverlay}
    />
  );
}
