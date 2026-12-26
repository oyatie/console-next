// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ComponentProps } from "react";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { StatRow, type StatRowItem } from "../../../ui/key-value/key-value";
import { Meter } from "../../../ui/meter/meter";
import { MeterBand, MeterLegend, type MeterLegendItem } from "../../../ui/meter/meter-legend";
import { FormRow, FormRowList, FormSection } from "../../../ui/patterns/form-section";
import { leaveOptionLabel, type LeaveRequestView } from "../api";
import { leaveKindText } from "../../../lib/labels";
import { leavePeriodText, leaveText } from "../../../lib/leave-text";
import { leaveDaysText } from "../../../lib/pure/leave-days";
import { formatLeaveDays, type LeaveOptionKind } from "../domain/leave-form";
import s from "./leave-request-page.module.css";

function requestStatusMeta(status: LeaveRequestView["status"]): { label: string; tone: ComponentProps<typeof Chip>["tone"] } {
  switch (status) {
    case "approved":
      return { label: t("leave.status.approved"), tone: "ok" };
    case "rejected":
      return { label: t("leave.status.rejected"), tone: "danger" };
    case "returned":
      return { label: t("leave.status.returned"), tone: "warn" };
    case "time_change_consult":
      return { label: t("leave.status.consult"), tone: "warn" };
    default:
      return { label: t("leave.status.pending"), tone: "info" };
  }
}

export function LeaveBalanceSummary({
  statItems,
  meter,
  legendItems,
}: {
  statItems: readonly StatRowItem[];
  meter: { value: number; pending: number; max: number; warn: boolean; valueText: string };
  legendItems: readonly MeterLegendItem[];
}) {
  return (
    <>
      <StatRow items={statItems} label={t("leave.balance.label")} />
      <MeterBand>
        <Meter
          value={meter.value}
          pending={meter.pending}
          max={meter.max}
          cells={30}
          warn={meter.warn}
          label={t("leave.meter.label")}
          valueText={meter.valueText}
        />
        <MeterLegend items={legendItems} />
      </MeterBand>
    </>
  );
}

export function LeaveStatusBanners({
  hasBalance,
  filingReady,
  receipt,
  onResetReceipt,
}: {
  hasBalance: boolean;
  filingReady: boolean;
  receipt: { kind: LeaveOptionKind; startDate: string; endDate: string; days: number } | null;
  onResetReceipt: () => void;
}) {
  return (
    <>
      {hasBalance && !filingReady ? (
        <Banner tone="warn" title={t("leave.filing.homeBranchRequired.title")}>
          {t("leave.filing.homeBranchRequired.reason")}
        </Banner>
      ) : null}
      {receipt ? (
        <Banner
          tone="ok"
          live="polite"
          title={t("leave.receipt.title")}
          actions={
            <Button size="sm" onClick={onResetReceipt}>
              {t("leave.receipt.another")}
            </Button>
          }
        >
          {t("leave.receipt.summary", {
            kind: leaveOptionLabel(receipt.kind),
            period:
              receipt.startDate === receipt.endDate
                ? fmtDate(receipt.startDate, { weekday: "short" })
                : t("leave.history.period", {
                    start: fmtDate(receipt.startDate, { weekday: "short" }),
                    end: fmtDate(receipt.endDate, { weekday: "short" }),
                  }),
            days: formatLeaveDays(receipt.days),
          })}
        </Banner>
      ) : null}
    </>
  );
}

/** `onWithdraw`: takes back a request nobody has decided, so each of those is listed however old it is. */
export function LeaveHistorySection({ items, onWithdraw }: { items: readonly LeaveRequestView[]; onWithdraw?: (item: LeaveRequestView) => void }) {
  if (items.length === 0) return null;
  return (
    <FormSection>
      <div className={s.historyHead}>
        <span className="t-sm t-medium t-ink">{t("leave.history.title")}</span>
      </div>
      <FormRowList label={t("leave.history.title")}>
        {items.filter((item, index) => index < 5 || (onWithdraw && item.status === "pending")).map((item) => {
          const meta = requestStatusMeta(item.status);
          // The exact charge when the server sent one; a request without one carries whole or half days.
          const daysLabel = t("leave.balance.days", { days: leaveDaysText(item.charge_units) ?? String(item.days) });
          return (
            <FormRow
              key={item.id}
              primary={`${leaveKindText(item)} · ${daysLabel}`}
              end={<div className={s.historyEnd}>
                <Chip tone={meta.tone}>{meta.label}</Chip>
                {onWithdraw && item.status === "pending" && (
                  <Button size="sm" aria-label={`${t("composer.verb.withdraw")}: ${leaveText(item)}`} onClick={() => onWithdraw(item)}>{t("composer.verb.withdraw")}</Button>
                )}
              </div>}
              secondary={item.decision_comment ? `${leavePeriodText(item)} · ${item.decision_comment}` : leavePeriodText(item)}
            />
          );
        })}
      </FormRowList>
    </FormSection>
  );
}
