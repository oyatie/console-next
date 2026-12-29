// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, useCallback } from "react";
import { useNavigate } from "@tanstack/react-router";
import { t, type MessageId } from "@console/i18n";
import { fmtMonth, fmtNumber } from "@console/i18n/format";
import { ChevronDown, ChevronUp } from "lucide-react";
import { chunk } from "../../../lib/chunk-guard";
import { useReleaseToggle } from "../../../lib/release-toggles";
import { Button } from "../../../ui/button/button";
import { EmptyState } from "../../../ui/empty-state";
import { StatRow } from "../../../ui/key-value/key-value";
import { RegisterTotals } from "../../../ui/patterns/register-totals";
import {
  RegisterFootBar,
  RegisterNowrap,
  RegisterTotalsStrip,
} from "../../../ui/patterns/register-totals-parts";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import { StepLine } from "../../../ui/step-line/step-line";
import { resolveRunStageAction } from "../domain/run-lifecycle";
import { buildRunStageSteps, buildRunStatusSegments } from "../present";
import { RunRegisterTable } from "./run-console-columns";
import { RunPayslipPreview } from "./run-console-preview";
import { RunActionSheets, RunPrecheckBlockers } from "./run-console-sheets";
import { RunConsoleFilters, RunConsoleTools } from "./run-console-toolbar";
import { RunRejection } from "./run-rejection";
import { RunSettlementStatement } from "./run-settlement-statement";
import { useRunConsole } from "./use-run-console";

const RunLifecycleSheet = lazy(() => chunk(import("./run-lifecycle-sheets")).then(m => ({ default: m.RunLifecycleSheet })));
const RunLifecyclePane = lazy(() => chunk(import("./run-lifecycle-pane")).then(m => ({ default: m.RunLifecyclePane })));

const formatWonOrDash = (value: number | null | undefined) =>
  typeof value === "number" && Number.isFinite(value) ? t("payroll.employee.won", { amount: fmtNumber(value) }) : "—";

/** Console (`P6` `RegisterTotals`) view for `/payroll/runs/$id`. */
export function RunConsole({ id, scope }: { id: string; scope?: { workplaceId?: string } }) {
  const navigate = useNavigate();
  const handleSelectRun = useCallback(
    // Another period or pay group of the run's entity: its workplaces are the same, so the workplace stays chosen.
    (nextId: string) => {
      void navigate({ to: "/payroll/runs/$id", params: { id: nextId }, search: { workplace: scope?.workplaceId } });
    },
    [navigate, scope?.workplaceId],
  );
  // The register's workplace filter is not on the approved run board yet: released by toggle, kept in the URL.
  const filtersReleased = useReleaseToggle("payroll-register-filters");
  const setWorkplaceId = useCallback(
    (workplace: string | undefined) => void navigate({ to: "/payroll/runs/$id", params: { id }, search: { workplace }, replace: true }),
    [navigate, id],
  );
  const c = useRunConsole(id, handleSelectRun, filtersReleased ? { workplaceId: scope?.workplaceId, setWorkplaceId } : undefined);
  const retroEnabled = useReleaseToggle("payroll-retro");
  const approvalsReleased = useReleaseToggle("approvals");
  const { effectiveDetail, effectiveRun, pagination } = c;
  const limited = effectiveDetail?.scope_limited === true;
  const stageAction = effectiveRun && !limited ? resolveRunStageAction(effectiveRun.status, { approvalsReleased, canWithdraw: effectiveDetail?.can_withdraw === true }) : null;
  const toCheck = Boolean(c.attendanceOpenWarning || c.attentionCount > 0 || effectiveDetail?.exceptions_open);
  const showStatutoryLink = Boolean(
    effectiveRun && ["APPROVED", "DISBURSEMENT_SCHEDULED", "PAID", "ISSUED"].includes(effectiveRun.status),
  );
  const rangeLabel = effectiveDetail
    ? pagination.rangeFrom > 0
      ? t("payroll.run.range", { from: pagination.rangeFrom, to: pagination.rangeTo, total: effectiveDetail.lines_total })
      : t("payroll.run.shownOfTotal", { shown: 0, total: effectiveDetail.lines_total })
    : "";

  // The head's row draws once the pay group's name is known: drawn with the month alone, the name landing later would
  // wrap the tools and the stage action onto the next line under the pointer.
  const headReady = c.groupsAnswered;
  return (
    <RegisterTotals
      q={c.q}
      head={{
        title: t("payroll.title"),
        titleId: "payroll-run-title",
        meta: headReady && c.groupPeriodLabel ? <bdi>{c.groupPeriodLabel}</bdi> : undefined,
        filters: headReady && c.routeDetail ? (
          <RunConsoleFilters
            activePeriod={c.activePeriod}
            setPeriodOverride={c.setPeriodOverride}
            payGroupOptions={c.payGroupOptions}
            activeGroupKey={c.activeGroupKey}
            setGroupOverride={c.setGroupOverride}
            scopeMismatch={c.scopeMismatch}
            filter={c.filter}
            handleFilterChange={c.handleFilterChange}
            runHeadcount={c.runHeadcount}
            hasBankIssues={c.hasBankIssues}
            attentionCount={c.attentionCount}
            findQuery={c.findQuery}
            handleFindChange={c.handleFindChange}
            setComposing={c.setComposing}
            lineFilters={c.lineFilters}
            wholeRun={c.wholeRun}
          />
        ) : undefined,
        tools:
          headReady && !limited && effectiveDetail && effectiveRun ? (
            <RunConsoleTools
              sideTab={c.sideTab}
              onToggleSideTab={tab => c.setSideTab(prev => (prev === tab ? null : tab))}
              showStatutoryLink={showStatutoryLink}
              canRecalculate={effectiveRun.status === "CALCULATED"}
              onRecalculate={() => c.setLifecycleSheet("calculate")}
              onOpenRetro={retroEnabled ? () => c.setRetroOpen(true) : undefined}
              onOpenExport={() => c.setExportOpen(true)}
              showPreview={c.showPreview}
              onTogglePreview={() => c.setShowPreview(prev => !prev)}
            />
          ) : undefined,
        primary:
          headReady && effectiveDetail && effectiveRun && stageAction
            ? {
                id: "lifecycle",
                label: t(stageAction.labelKey as MessageId),
                onAction: () => {
                  if (stageAction.kind === "sheet") c.setLifecycleSheet(stageAction.sheet);
                  else if (stageAction.kind === "approval") {
                    void navigate({ to: "/approvals/$approvalId", params: { approvalId: `payroll_run:${effectiveRun.id}` } });
                  } else c.setSideTab(stageAction.pane);
                },
              }
            : undefined,
      }}
      totals={
        effectiveDetail && effectiveRun ? (
          <RegisterTotalsStrip
            stageLabel={t("payroll.stages.title")}
            stageRail={<StepLine label={t("payroll.stages.title")} steps={buildRunStageSteps(effectiveRun)} />}
            stats={
              <StatRow
                label={t("payroll.title")}
                items={[
                  { key: "target", label: t("payroll.run.statTarget"), value: t("payroll.run.personCount", { count: c.runHeadcount }) },
                  { key: "gross", label: t("payroll.run.statGross"), value: formatWonOrDash(effectiveDetail.calculation?.total_gross_won) },
                  { key: "ded", label: t("payroll.run.statDeductions"), value: formatWonOrDash(effectiveDetail.calculation?.total_deductions_won) },
                  { key: "net", label: t("payroll.run.statNet"), value: formatWonOrDash(effectiveDetail.calculation?.total_net_won) },
                ].map(item => (c.wholeRun ? { ...item, meta: t("payroll.run.wholeRun") } : item))}
              />
            }
          />
        ) : null
      }
      blockers={
        limited ? <bdi role="note">{t("payroll.run.scopedSubtotal")}</bdi> :
        effectiveDetail && effectiveRun && (effectiveDetail.rejection || toCheck) ? (
          <>
            {effectiveDetail.rejection && <RunRejection rejection={effectiveDetail.rejection} />}
            {toCheck && (
              <RunPrecheckBlockers
                attendanceOpenWarning={c.attendanceOpenWarning}
                runStatus={effectiveRun.status}
                attentionCount={c.attentionCount}
                hasBankIssues={c.hasBankIssues}
                readyCount={c.readyCount}
                exceptionsOpen={effectiveDetail.exceptions_open}
                filter={c.filter}
                onToggleFilter={() => c.handleFilterChange(c.filter === "attention" ? "all" : "attention")}
                onInspectExceptions={() => c.setSideTab("exceptions")}
              />
            )}
          </>
        ) : null
      }
      register={
        c.scopeState === "resolving" ? (
          <Skeleton bones={["title", "row", "row", "row", "row"]} label={t("common.loading")} />
        ) : c.scopeState === "missing" ? (
          <EmptyState
            title={t("payroll.run.emptyPeriod", { month: fmtMonth(c.activePeriod) })}
            reason={null}
            actions={
              c.routeRun ? (
                <Button onClick={c.resetScope}>{t("payroll.run.backToMonth", { month: fmtMonth(c.routeRun.attribution_month) })}</Button>
              ) : undefined
            }
          />
        ) : c.visibleLines.length === 0 ? (
          !c.isPlaceholderData && c.lines.length === 0 && c.filter === "all" && !c.findQuery.trim() && !c.debouncedQ ? (
            <EmptyState title={t("payroll.run.emptyLines")} reason={null} />
          ) : (
            <EmptyState
              title={t("payroll.run.noMatch")}
              reason={null}
              actions={<Button onClick={c.resetFilters}>{t("payroll.run.resetFilter")}</Button>}
            />
          )
        ) : (
          <RunRegisterTable
            lines={c.visibleLines}
            linesTotal={effectiveDetail?.lines_total ?? c.visibleLines.length}
            selectedId={c.activeLine?.id}
            onSelect={c.setSelectedId}
            checkedIds={c.checkedIds}
            onToggleRow={(rowId, checked) =>
              c.setCheckedIds(prev => {
                const next = new Set(prev);
                if (checked) next.add(rowId);
                else next.delete(rowId);
                return next;
              })
            }
            onToggleAll={checked => c.setCheckedIds(checked ? new Set(c.visibleLines.map(line => line.id)) : new Set())}
          />
        )
      }
      foot={
        effectiveDetail && effectiveRun ? (
          <>
            {pagination.showBar ? (
              <RegisterFootBar
                range={rangeLabel}
                actions={
                  <>
                    {pagination.hasPrevPage && (
                      <Button size="sm" onClick={() => c.setOffset(pagination.prevOffset)}>
                        <ChevronUp size={13} aria-hidden="true" />
                        <RegisterNowrap>{t("payroll.run.prevPage", { count: pagination.prevCount })}</RegisterNowrap>
                      </Button>
                    )}
                    {pagination.hasNextPage && (
                      <Button size="sm" onClick={() => c.setOffset(pagination.nextOffset)}>
                        <ChevronDown size={13} aria-hidden="true" />
                        <RegisterNowrap>{t("payroll.run.nextPage", { count: pagination.nextCount })}</RegisterNowrap>
                      </Button>
                    )}
                  </>
                }
              />
            ) : null}
            <RunSettlementStatement summary={effectiveDetail.source_summary} />
          </>
        ) : null
      }
      preview={
        c.showPreview && effectiveDetail && effectiveRun && c.activeLine ? (
          <RunPayslipPreview
            detail={effectiveDetail}
            line={c.activeLine}
            rates={c.ratesData}
            onRecordPay={!limited && ["ATTENDANCE_CLOSED", "CALCULATED"].includes(effectiveRun.status) ? () => c.setLifecycleSheet("calculate") : undefined}
          />
        ) : null
      }
      record={
        !limited && c.sideTab && effectiveDetail && effectiveRun
          ? {
              id: `run-${c.sideTab}`,
              label: t(`payrollRun.tool.${c.sideTab}`),
              title: t(`payrollRun.tool.${c.sideTab}`),
              onClose: () => c.setSideTab(null),
              children: (
                <Suspense fallback={null}>
                  <RunLifecyclePane key={effectiveDetail.run.id + c.sideTab} tab={c.sideTab} detail={effectiveDetail}
                    onFind={name => { c.resetFilters(); c.handleFindChange(name); }} />
                </Suspense>
              ),
            }
          : null
      }
      statusSegments={
        c.dataReady && effectiveDetail && effectiveRun
          ? buildRunStatusSegments({
              runHeadcount: c.runHeadcount,
              rangeFrom: pagination.rangeFrom,
              rangeTo: pagination.rangeTo,
              checkedLines: c.checkedOnPage,
              selectedStatusLine: c.selectedStatusLine,
              selectedStatusCount: c.selectedStatusCount,
              selectedStatusName: c.selectedStatusName,
              attentionCount: c.attentionCount,
              hasBankIssues: c.hasBankIssues,
              wholeRun: c.wholeRun,
            })
          : null
      }
      overlays={
        !limited && <>
          <RunActionSheets
            detail={effectiveDetail}
            entityLabel={c.entityLabel}
            groupLabel={c.groupLabel}
            visibleLines={c.visibleLines}
            exportOpen={c.exportOpen}
            onCloseExport={() => c.setExportOpen(false)}
            retroOpen={retroEnabled && c.retroOpen}
            onCloseRetro={() => c.setRetroOpen(false)}
          />
          {c.lifecycleSheet && effectiveDetail && effectiveRun && (
            <Suspense fallback={null}>
              <RunLifecycleSheet
                key={effectiveDetail.run.id + "/" + c.lifecycleSheet}
                kind={c.lifecycleSheet}
                detail={effectiveDetail}
                runHeadcount={c.runHeadcount}
                bankHoldCount={effectiveDetail.missing_bank_account_count}
                onClose={() => c.setLifecycleSheet(null)}
              />
            </Suspense>
          )}
        </>
      }
    />
  );
}
