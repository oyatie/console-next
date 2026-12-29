// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { FileSpreadsheet, X } from "lucide-react";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { queryView, type ReadState } from "../../../lib/react/query-view";
import { useManagedLogins } from "../../../reference/authz/ui/use-managed-logins";
import { Banner } from "../../../ui/banner/banner";
import { Button, IconButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { Crumbs } from "../../../ui/page-head/crumbs";
import { WizardPattern } from "../../../ui/patterns/wizard";
import { WorklistPadded } from "../../../ui/patterns/worklist-parts";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { StepLine } from "../../../ui/step-line/step-line";
import type { ApplyJob } from "../domain/contract";
import { importError } from "../present";
import { DoneStep } from "./done-step";
import type { DryRunConsoleParts } from "./dryrun-step";
import { JobStep } from "./job-step";
import { PreviewStep, type PreviewConsoleParts } from "./preview-step";
import { RecentRuns } from "./recent-runs";
import { UploadStep } from "./upload-step";
import { IMPORT_STEPS, useImportWorkspace } from "./use-import-workspace";
import s from "./import-console.module.css";

const DryRunStep = lazy(() => chunk(import("./dryrun-step")).then((m) => ({ default: m.DryRunStep })));
const ImportConsoleInspector = lazy(() => chunk(import("./dryrun-step")).then((m) => ({ default: m.ImportConsoleInspector })));
const SheetEntry = lazy(() => chunk(import("./sheet-entry")).then((m) => ({ default: m.SheetEntry })));
const READY_SHELL: ReadState = { isPending: false, error: null, data: true, refetch: () => Promise.resolve() };

export function ImportConsole() {
  const ws = useImportWorkspace();
  const { references, guided, failedName, mode, run, source, mapping, setMapping, preview, picks, setPicks, dry, setDry, signal, report, jobRun, setJobRun, expired, setExpired, step, at, reread, reperiod, forgetReading, restart, toSheets, onApplied, onJobFailed, startPreview, sheet, setSheet, land, setMode, closeWorkspace } = ws;
  const logins = useManagedLogins() === "all";
  const backLabel = mode === "sheet" ? t("importEntry.back") : undefined;

  const renderWizard = ({ body, foot, aside, asideLabel, consequence, notice, actions, stickyActions = true }: {
    body: ReactNode; foot?: ReactNode; aside?: ReactNode; asideLabel?: string; consequence?: ReactNode; notice?: ReactNode; actions: ReactNode; stickyActions?: boolean;
  }) => (
    <WizardPattern
      q={READY_SHELL}
      head={{
        titleId: "import-title",
        crumbs: <Crumbs items={[<Link key="people" to="/people" search={{}}>{t("people.title")}</Link>]} current={t("import.crumb")} />,
        title: t("import.title"),
        tools: (
          <>
            {source && <Chip><FileSpreadsheet size={14} aria-hidden /> {source.file.name}</Chip>}
            <IconButton label={t("import.close")} onClick={closeWorkspace}><X size={16} aria-hidden /></IconButton>
          </>
        ),
      }}
      steps={<StepLine label={t("import.steps")} steps={IMPORT_STEPS.map((key, i) => ({ key, label: t(`import.step.${key}`), state: i < at || step === "done" ? "done" : i === at ? "current" : "waiting" }))} />}
      notes={
        <>
          {expired && (
            <Banner tone="danger" live="assertive" actions={<Button variant="primary" disabled={reread.isPending} onClick={() => reread.mutate(mapping)}>{t("import.expired.reread")}</Button>}>
              {t("import.expired")}
            </Banner>
          )}
          {step !== "preview" && <CommandError error={reread.error} own={importError} />}
        </>
      }
      body={<div className={s.stack}>{body}</div>}
      foot={foot}
      aside={aside}
      asideLabel={asideLabel}
      consequence={consequence}
      notice={notice}
      actions={actions}
      stickyActions={stickyActions}
    />
  );

  if (step === "preview" && preview && picks) {
    return (
      <PreviewStep
        preview={preview}
        picks={picks}
        mapping={mapping}
        rereading={reread.isPending || reperiod.isPending}
        reading={reread.isSending || reperiod.isSending}
        remapError={reread.error ?? reperiod.error}
        onAnswer={setMapping}
        onReread={(m) => reread.mutateAsync(m)}
        onCurrent={forgetReading}
        onPeriod={(period) => reperiod.mutate(period)}
        signal={signal}
        onDryRun={setDry}
        onExpired={() => setExpired(true)}
        onRestart={restart}
        restartLabel={backLabel}
        consoleShell={(parts: PreviewConsoleParts) =>
          renderWizard({ body: parts.body, aside: parts.aside, asideLabel: t("import.columns"), notice: parts.notice, actions: parts.actions })
        }
      />
    );
  }

  if (step === "dryrun" && preview && picks && dry) {
    return (
      <Suspense fallback={<ReadSkeleton layout="form" />}>
        <DryRunStep
          picks={picks}
          onPicks={setPicks}
          dry={dry}
          preview={preview}
          signal={signal}
          onDryRun={setDry}
          onApplied={onApplied}
          onJob={(j: ApplyJob) => setJobRun(j.run_id)}
          onExpired={() => setExpired(true)}
          onSheets={toSheets}
          onRestart={restart}
          restartLabel={backLabel}
          consoleShell={(parts: DryRunConsoleParts) =>
            renderWizard({
              body: parts.body,
              aside: <ImportConsoleInspector dry={dry} picks={picks} currentItem={parts.currentItem} activeRow={parts.activeRow} sexMapped={parts.sexMapped} busy={parts.resolveBusy} onResolve={parts.onResolve} onSheets={parts.onSheets} onDryRun={parts.onDryRun} onExpired={parts.onExpired} />,
              asideLabel: t("import.dry.inspector"),
              consequence: parts.consequence,
              notice: <>{parts.changed > 0 && <Banner tone="warn">{t("import.changed", { count: parts.changed })}</Banner>}{parts.notice}</>,
              actions: parts.actions,
            })
          }
        />
      </Suspense>
    );
  }

  if (step === "job" && jobRun) {
    return renderWizard({ body: <JobStep runId={jobRun} onDone={onApplied} onFailed={onJobFailed} />, actions: <Link to="/people" search={{}} className={buttonClass("secondary")}>{t("importJob.toRoster")}</Link>, stickyActions: false });
  }

  if (step === "done" && (run ?? jobRun ?? preview?.run_id)) {
    return renderWizard({
      body: <DoneStep report={report ?? undefined} runId={(run ?? jobRun ?? preview?.run_id)!} uploaded={source && preview ? { file: source.file, preview } : undefined} shellActions />,
      aside: (
        <Card titleId="import-done-aside" title={t("import.done.actions")}>
          <WorklistPadded>
            <div className={s.guide}>
              <Link to="/people/records/import" className={buttonClass("secondary")}>{t("empRec.import.link")}</Link>
              <Link to="/people/data-health" className={buttonClass("secondary")}>{t("import.gaps.dataHealth")}</Link>
              <Link to="/people/unplaced" className={buttonClass("ghost")}>{t("unplaced.title")}</Link>
              {/* Codes are handed out once the data is right. Its right can also arrive after the page is drawn: last, it moves none. */}
              {logins && <Link to="/people" search={{ bulk: "logins" }} className={buttonClass("secondary")}>{t("setup.fix.hand_out_logins")}</Link>}
            </div>
          </WorklistPadded>
        </Card>
      ),
      asideLabel: t("import.done.actions"),
      // Keyed, so the job step's link is replaced by these rather than renamed and moved under the pointer.
      actions: (
        <>
          <Link key="again" to="/people/import" search={{}} className={buttonClass("secondary")} reloadDocument>{t("import.again")}</Link>
          <Link key="people" to="/people" search={{}} className={buttonClass("primary")}>{t("import.viewEmployees")}</Link>
        </>
      ),
    });
  }

  return renderWizard({
    body: (
      <>
        {references.data === undefined && (
          <DisabledReason
            control={(p) => <Button {...p} variant="primary">{t("uiFileDrop.pick")}</Button>}
            reason={t(queryView(references) === "denied" ? "common.denied.reason" : "importReference.required")}
          />
        )}
        <QueryState q={references} layout="form" own={() => t("importReference.failed", { name: failedName })}>
          {() => (
            <>
              {/* Three ways in, asked once: a file, a pasted list, or the sheet right here. The form to fill in sits with the file pick. */}
              <div role="group" aria-label={t("setup.paste.source")} className="row wrap">
                <Button aria-pressed={!mode} onClick={() => mode && setMode()}>{t("importEntry.upload")}</Button>
                <Button aria-pressed={mode === "paste"} onClick={() => setMode("paste")}>{t("setup.path.paste")}</Button>
                <Button aria-pressed={mode === "sheet"} onClick={() => setMode("sheet")}>{t("importEntry.open")}</Button>
              </div>
              {mode === "sheet" ? (
                <Suspense fallback={<ReadSkeleton layout="grid" />}>
                  <SheetEntry sheet={sheet} onSheet={setSheet} onPreview={startPreview} land={land} />
                </Suspense>
              ) : <UploadStep key={mode ?? "file"} paste={mode === "paste"} onPreview={startPreview} />}
            </>
          )}
        </QueryState>
      </>
    ),
    foot: references.data !== undefined && <RecentRuns />,
    aside: guided && (
      <Card titleId="import-aside-guide" title={t("import.aside.guide")}>
        <WorklistPadded>
          <div className={s.guide}>
            <Link to="/people/data-health" className={buttonClass("secondary")}>{t("import.aside.healthLink")}</Link>
            <Link to="/people/records/import" className={buttonClass("ghost")}>{t("empRec.import.link")}</Link>
          </div>
        </WorklistPadded>
      </Card>
    ),
    asideLabel: t("import.aside.guide"),
    // The head's close leaves for the people list; nothing is applying yet, so the foot has nothing to add.
    actions: null,
    stickyActions: false,
  });
}
