// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import type { StatRowItem } from "../../ui/key-value/key-value";
import type { MeterLegendItem } from "../../ui/meter/meter-legend";
import { leaveOptionLabel, type ApprovalPreviewStep, type TeamOverlapView } from "./api";
import { formatLeaveDays, type LeaveOptionKind } from "./domain/leave-form";

/** Formats team leave overlap summary copy for `/leave`, returning null when no team context is available. */
export function formatTeamOverlapSummary(
  overlap: TeamOverlapView | undefined,
  fallbackOrgUnit?: string | null,
): { names: string; ratio: string } | null {
  if (!overlap) return null;
  const unit = overlap.org_unit?.trim() || fallbackOrgUnit?.trim() || "";
  if (!unit && overlap.active_count === 0) return null;
  const names =
    overlap.out_count === 0
      ? t("leave.teamOverlap.none")
      : overlap.out_count <= 2 || (overlap.members_out.length <= 2 && overlap.out_count <= overlap.members_out.length)
        ? overlap.members_out.map((m) => m.name).join(", ")
        : t("leave.teamOverlap.membersAndMore", {
            names: overlap.members_out.slice(0, 2).map((m) => m.name).join(", "),
            count: Math.max(1, overlap.out_count - 2),
          });
  const ratio = unit
    ? t("leave.teamOverlap.count", { unit, active: overlap.active_count, out: overlap.out_count })
    : t("leave.teamOverlap.countNoUnit", { active: overlap.active_count, out: overlap.out_count });
  return { names, ratio };
}

/**
 * The approval steps in order. People who share a step may each decide it alone; a step naming nobody keeps a neutral
 * wording. Until leave approval is `released` nobody can be given the right to decide, so their absence is not news.
 */
export function formatApprovalSteps(steps: readonly ApprovalPreviewStep[], released: boolean): string[] {
  return [...new Set(steps.map(step => step.order))].map(order => {
    const group = steps.filter(step => step.order === order);
    const names = group.map(step => [step.approver_name, step.approver_position].filter(Boolean).join(" ")).filter(Boolean);
    const kind = group[0]!.step_kind;
    if (names.length === 0) return t(kind === "unit_lead" ? "leave.approval.unitLead" : kind === "nobody" && released ? "leave.approval.nobody" : "leave.approval.branchHr");
    return names.length <= 2 ? names.join(", ") : t("leave.teamOverlap.membersAndMore", { names: names.slice(0, 2).join(", "), count: names.length - 2 });
  });
}

/** Builds the balance summary tiles, segmented meter props, and consequence strip for `/leave`. */
export function buildLeaveBalanceView({
  accrued,
  used,
  remaining,
  requestedDays,
  remainingAfter,
  kind,
}: {
  accrued: number | null;
  used: number | null;
  remaining: number | null;
  requestedDays: number;
  remainingAfter: number | null;
  kind: LeaveOptionKind;
}) {
  const unset = t("leave.balance.unset");
  const formatDaysValue = (n: number | null) =>
    n == null ? unset : t("leave.balance.days", { days: formatLeaveDays(n) });
  const balanceStatItems: readonly StatRowItem[] = [
    { key: "accrued", label: t("leave.balance.accrued"), value: formatDaysValue(accrued) },
    { key: "used", label: t("leave.balance.used"), value: formatDaysValue(used) },
    { key: "remaining", label: t("leave.balance.remaining"), value: formatDaysValue(remaining), tone: "muted" },
  ];
  const legendItems: readonly MeterLegendItem[] = [
    { key: "used", swatch: "used", label: t("leave.meter.used", { days: used != null ? formatLeaveDays(used) : unset }) },
    { key: "pending", swatch: "pending", label: t("leave.meter.pending", { days: formatLeaveDays(requestedDays) }), strong: true },
    { key: "after", swatch: "rest", label: t("leave.meter.after", { days: remainingAfter != null ? formatLeaveDays(remainingAfter) : unset }) },
  ];
  const meterData = {
    value: used ?? 0,
    pending: requestedDays,
    max: accrued ?? 0,
    warn: remainingAfter != null && remainingAfter < 0,
    valueText: t("leave.meter.valueText", {
      accrued: accrued != null ? formatLeaveDays(accrued) : unset,
      used: used != null ? formatLeaveDays(used) : unset,
      pending: formatLeaveDays(requestedDays),
      after: remainingAfter != null ? formatLeaveDays(remainingAfter) : unset,
    }),
  };
  const consequenceItems: readonly StatRowItem[] = [
    { key: "current", label: t("leave.summary.current"), value: formatDaysValue(remaining) },
    {
      key: "requested",
      label: t("leave.summary.requested"),
      value: t("leave.summary.requestedValue", { kind: leaveOptionLabel(kind), days: formatLeaveDays(requestedDays) }),
    },
    { key: "after", label: t("leave.summary.after"), value: formatDaysValue(remainingAfter), tone: "primary" },
  ];
  return { balanceStatItems, legendItems, meterData, consequenceItems };
}
