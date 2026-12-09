// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { StatRow } from "../../../ui/key-value/key-value";
import type { ScheduleTree } from "../api";
import { duration, signedDuration } from "../domain/minutes";
import type { OpenIssueRow, summarizeMonth } from "../domain/month-console-summary";
import { EntitySummaryStrip } from "./entity-summary-strip";
import type { ScopeSelection } from "./scope-picker";
import cs from "./attendance-console.module.css";

type TreeNode = ScheduleTree["nodes"][number];

export function MonthConsoleSummary({
  entityNodes,
  selectedEntity,
  entityId,
  wp,
  summary,
  workPatternSummary,
  openIssues,
  totalIssues,
  onSelectScope,
}: {
  entityNodes: readonly TreeNode[];
  selectedEntity?: TreeNode;
  entityId?: string;
  wp?: string;
  summary: ReturnType<typeof summarizeMonth>;
  workPatternSummary?: string | null;
  openIssues: readonly OpenIssueRow[];
  totalIssues: number;
  onSelectScope: (next: ScopeSelection) => void;
}) {
  return (
    <div className={cs.entitySummaryStack}>
      <EntitySummaryStrip
        entities={entityNodes}
        activeEntityId={entityId}
        hasWorkplaceFilter={Boolean(wp)}
        onSelect={onSelectScope}
      />
      <StatRow
        label={t("attendance.title")}
        items={[
          {
            key: "scope",
            label: selectedEntity ? selectedEntity.name : t("attendance.monthConsole.summary.scope"),
            value: t("attendance.people", { count: summary.total }),
            meta:
              workPatternSummary ??
              (entityNodes.length > 1 && !selectedEntity
                ? t("attendance.scope.entityCount", { count: entityNodes.length })
                : undefined),
          },
          {
            key: "scheduled",
            label: t("attendanceRecords.card.scheduledDays"),
            value: t("attendanceRecords.card.days", { count: summary.scheduledDays }),
          },
          {
            key: "holidays",
            label: t("attendance.monthConsole.summary.weekdayHolidays"),
            value: t("attendanceRecords.card.days", { count: summary.weekdayHolidays }),
          },
          {
            key: "recognised",
            label: t("attendanceRecords.total.recognised"),
            value: summary.recognisedMinutes ? duration(summary.recognisedMinutes) : "–",
          },
          ...(summary.hasPlannedVsActual
            ? [
                {
                  key: "plannedVsActual",
                  label: t("attendance.pva.summaryLabel"),
                  value: t("attendance.pva.pair", {
                    actual: duration(summary.actualWorkedMinutes),
                    scheduled: duration(summary.scheduledMinutes),
                  }),
                  meta: t("attendance.pva.breakdown", {
                    variance: signedDuration(summary.varianceMinutes),
                    overtime: duration(summary.overtimeMinutes),
                    night: duration(summary.nightMinutes),
                    holiday: duration(summary.holidayMinutes),
                  }),
                  tone: (summary.varianceMinutes < 0 ? "warn" : undefined) as "warn" | undefined,
                },
              ]
            : []),
          {
            key: "outside",
            label: t("attendanceRecords.total.approved"),
            value: summary.outsideMinutes ? duration(summary.outsideMinutes) : "–",
            meta:
              summary.unapprovedMinutes > 0
                ? t("attendance.monthConsole.summary.unapprovedMeta", { duration: duration(summary.unapprovedMinutes) })
                : undefined,
          },
          {
            key: "issues",
            label: t("attendance.monthConsole.summary.openIssues"),
            value: t("attendance.count", { count: openIssues.length }),
            meta:
              totalIssues > 0
                ? t("attendance.monthConsole.summary.issueMeta", {
                    blocking: summary.blockingCount,
                    decision: summary.decisionCount,
                  })
                : undefined,
            tone: summary.blockingCount > 0 ? "danger" : openIssues.length > 0 ? "warn" : undefined,
          },
        ]}
      />
    </div>
  );
}
