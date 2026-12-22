// SPDX-License-Identifier: LicenseRef-Proprietary
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { AlertTriangle, CheckSquare, CreditCard, Download, FileText, History } from "lucide-react";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { PeriodStepper } from "../../../ui/period-stepper/period-stepper";
import {
  RegisterNowrap,
  RegisterToolbarSearch,
  RegisterToolbarSelect,
} from "../../../ui/patterns/register-totals-parts";
import { WorklistSearchField, WorklistSegmentBar } from "../../../ui/patterns/worklist-parts";
import type { RegisterFilterMode } from "../domain/run-register";

type PayrollSideTab = "preflight" | "exceptions" | "delivery";
const ALL = "all";

/** The register's workplace filter, among the run's own legal entity's workplaces; the server narrows the lines and their total. */
interface RunLineFilters {
  workplace?: string;
  setWorkplace: (next: string | undefined) => void;
  workplaces: readonly { id: string; name: string }[];
}

export function RunConsoleFilters({
  activePeriod,
  setPeriodOverride,
  payGroupOptions,
  activeGroupKey,
  setGroupOverride,
  scopeMismatch = false,
  filter,
  handleFilterChange,
  runHeadcount,
  hasBankIssues,
  attentionCount,
  findQuery,
  handleFindChange,
  setComposing,
  lineFilters,
  wholeRun = false,
}: {
  activePeriod: string;
  setPeriodOverride: (value: string | undefined) => void;
  payGroupOptions: readonly { value: string; label: string }[];
  activeGroupKey: string;
  setGroupOverride: (value: string | undefined) => void;
  scopeMismatch?: boolean;
  filter: RegisterFilterMode;
  handleFilterChange: (next: RegisterFilterMode) => void;
  runHeadcount: number;
  hasBankIssues: boolean;
  attentionCount: number;
  findQuery: string;
  handleFindChange: (value: string) => void;
  setComposing: (composing: boolean) => void;
  lineFilters?: RunLineFilters;
  /** Narrowed lines beside the run's own counts: say the counts are the whole run's. */
  wholeRun?: boolean;
}) {
  return (
    <>
      <PeriodStepper unit="month" variant="boxed" showCurrent={false} value={activePeriod} onChange={setPeriodOverride} />
      {payGroupOptions.length > 0 && (
        <RegisterToolbarSelect
          label={t("payroll.group")}
          value={activeGroupKey}
          onChange={setGroupOverride}
          options={payGroupOptions}
        />
      )}
      {!scopeMismatch && (
        <>
          {lineFilters && lineFilters.workplaces.length > 0 && (
            <RegisterToolbarSelect
              label={t("payroll.home.filter.workplace")}
              value={lineFilters.workplace ?? ALL}
              onChange={next => lineFilters.setWorkplace(next === ALL ? undefined : next)}
              options={[
                { value: ALL, label: t("payroll.home.filter.allWorkplaces") },
                ...lineFilters.workplaces.map(wp => ({ value: wp.id, label: wp.name })),
              ]}
            />
          )}
          {wholeRun && <RegisterNowrap>{t("payroll.run.wholeRunNote")}</RegisterNowrap>}
          <WorklistSegmentBar
            label={t("payroll.run.filterLabel")}
            value={filter}
            onChange={handleFilterChange}
            items={[
              { id: "all", label: t("home.inbox.filter.all"), count: fmtNumber(runHeadcount) },
              {
                id: "attention",
                label: hasBankIssues ? t("payroll.run.missingBankFilter") : t("payroll.run.attentionFilter"),
                count: fmtNumber(attentionCount),
                tone: attentionCount > 0 ? "danger" : undefined,
                icon: attentionCount > 0 ? <AlertTriangle size={12} aria-hidden="true" /> : undefined,
              },
            ]}
          />
          <RegisterToolbarSearch>
            <WorklistSearchField
              label={t("payroll.run.findPlaceholder")}
              value={findQuery}
              onChange={handleFindChange}
              onCompositionStart={() => setComposing(true)}
              onCompositionEnd={e => {
                setComposing(false);
                handleFindChange(e.currentTarget.value);
              }}
            />
          </RegisterToolbarSearch>
        </>
      )}
    </>
  );
}

export function RunConsoleTools({
  sideTab,
  onToggleSideTab,
  showStatutoryLink,
  canRecalculate,
  onRecalculate,
  onOpenRetro,
  onOpenExport,
  showPreview,
  onTogglePreview,
}: {
  sideTab: PayrollSideTab | null;
  onToggleSideTab: (tab: PayrollSideTab) => void;
  showStatutoryLink: boolean;
  canRecalculate?: boolean;
  onRecalculate?: () => void;
  onOpenRetro?: () => void;
  onOpenExport: () => void;
  showPreview: boolean;
  onTogglePreview: () => void;
}) {
  return (
    <>
      {canRecalculate && onRecalculate && (
        <Button size="sm" variant="secondary" onClick={onRecalculate}>
          <RegisterNowrap>{t("payroll.run.recalculate")}</RegisterNowrap>
        </Button>
      )}
      <Button size="sm" aria-pressed={sideTab === "preflight"} onClick={() => onToggleSideTab("preflight")}>
        <CheckSquare size={13} aria-hidden="true" />
        <RegisterNowrap>{t("payrollRun.tool.preflight")}</RegisterNowrap>
      </Button>
      <Button size="sm" aria-pressed={sideTab === "exceptions"} onClick={() => onToggleSideTab("exceptions")}>
        <AlertTriangle size={13} aria-hidden="true" />
        <RegisterNowrap>{t("payrollRun.tool.exceptions")}</RegisterNowrap>
      </Button>
      <Button size="sm" aria-pressed={sideTab === "delivery"} onClick={() => onToggleSideTab("delivery")}>
        <CreditCard size={13} aria-hidden="true" />
        <RegisterNowrap>{t("payrollRun.tool.delivery")}</RegisterNowrap>
      </Button>
      {showStatutoryLink && (
        <Link to="/statutory" className={buttonClass("secondary", { size: "sm" })}>
          <RegisterNowrap>{t("payrollRun.tool.statutory")}</RegisterNowrap>
        </Link>
      )}
      {onOpenRetro && (
        <Button size="sm" onClick={onOpenRetro}>
          <History size={13} aria-hidden="true" />
          <RegisterNowrap>{t("payroll.retro.button")}</RegisterNowrap>
        </Button>
      )}
      <Button size="sm" onClick={onOpenExport}>
        <Download size={13} aria-hidden="true" />
        <RegisterNowrap>{t("payroll.run.export")}</RegisterNowrap>
      </Button>
      <Button size="sm" aria-pressed={showPreview} onClick={onTogglePreview}>
        <FileText size={13} aria-hidden="true" />
        <RegisterNowrap>{t("payroll.run.previewToggle")}</RegisterNowrap>
      </Button>
    </>
  );
}
