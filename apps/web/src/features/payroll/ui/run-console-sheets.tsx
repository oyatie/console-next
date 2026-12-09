// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { Button } from "../../../ui/button/button";
import { Chip } from "../../../ui/chip";
import { RegisterBlockerItem, RegisterBlockerRow } from "../../../ui/patterns/register-totals-parts";
import { RunAttendanceBlocker } from "./run-attendance-blocker";
import { RunOpenExceptionsBlocker } from "./run-open-exceptions-blocker";
import type {
  PayrollLineSummary,
  PayrollRunDetail,
  RegisterFilterMode,
} from "../domain/run-register";

const RunExportsSheet = lazy(() => chunk(import("./run-exports-sheet")).then(m => ({ default: m.RunExportsSheet })));
const RunRetroSheet = lazy(() => chunk(import("./run-retro-sheet")).then(m => ({ default: m.RunRetroSheet })));

export function RunPrecheckBlockers({
  attendanceOpenWarning,
  runStatus,
  attentionCount,
  hasBankIssues,
  readyCount,
  exceptionsOpen,
  unreviewed,
  filter,
  onToggleFilter,
  onInspectExceptions,
}: {
  attendanceOpenWarning?: boolean;
  runStatus?: string;
  attentionCount: number;
  hasBankIssues: boolean;
  readyCount: number;
  exceptionsOpen: number;
  unreviewed: boolean;
  filter: RegisterFilterMode;
  onToggleFilter: () => void;
  onInspectExceptions?: () => void;
}) {
  return (
    <RegisterBlockerRow title={t("payroll.run.precheckTitle")}>
      {attendanceOpenWarning && <RunAttendanceBlocker runStatus={runStatus} />}
      {attentionCount > 0 && (
        <RegisterBlockerItem
          badge={<Chip tone="danger">{hasBankIssues ? t("payroll.run.missingBankChip", { count: attentionCount }) : t("payroll.run.attentionChip", { count: attentionCount })}</Chip>}
          note={hasBankIssues ? t("payroll.run.missingBankNote", { missing: attentionCount, ready: readyCount }) : t("payroll.run.attentionNote")}
          action={
            <Button size="sm" onClick={onToggleFilter}>
              {filter === "attention" ? t("payroll.run.showAll") : t("payroll.run.viewCount", { count: attentionCount })}
            </Button>
          }
        />
      )}
      {exceptionsOpen > 0 && onInspectExceptions && (
        <RunOpenExceptionsBlocker
          exceptionsOpen={exceptionsOpen}
          onInspectExceptions={onInspectExceptions}
        />
      )}
      {unreviewed && (
        <RegisterBlockerItem
          badge={<Chip tone="warn">{t("payroll.run.unreviewedBadge")}</Chip>}
          subject={t("payroll.run.unreviewedSubject")}
          note={t("payroll.run.unreviewedNote")}
        />
      )}
    </RegisterBlockerRow>
  );
}

export function RunActionSheets({
  detail,
  entityLabel,
  groupLabel,
  visibleLines,
  exportOpen,
  onCloseExport,
  retroOpen = false,
  onCloseRetro,
}: {
  detail?: PayrollRunDetail;
  entityLabel: string;
  groupLabel?: string;
  visibleLines: readonly PayrollLineSummary[];
  exportOpen: boolean;
  onCloseExport: () => void;
  retroOpen?: boolean;
  onCloseRetro?: () => void;
}) {
  return (
    <>
      {exportOpen && (
        <Suspense fallback={null}>
          <RunExportsSheet
            detail={detail}
            entityLabel={entityLabel}
            groupLabel={groupLabel}
            visibleLines={visibleLines}
            onClose={onCloseExport}
          />
        </Suspense>
      )}
      {retroOpen && detail && onCloseRetro && (
        <Suspense fallback={null}>
          <RunRetroSheet detail={detail} lines={detail.lines} onClose={onCloseRetro} />
        </Suspense>
      )}
    </>
  );
}
