import { useCallback, useEffect } from "react";
import { Link, useNavigate } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtZonedDateTime } from "@console/i18n/format";
import { downloadCsv } from "../../../lib/csv-download";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Card } from "../../../ui/card/card";
import { EnumValue } from "../../../ui/enum-value";
import { SectionHead } from "../../../ui/card/section-head";
import { applyJobQuery, crewsQuery, runQuery } from "../api";
import { IMPORT_RUN_STATUS } from "../../../lib/labels";
import type { ImportReport, ImportRow } from "../domain/contract";
import { ImportCrews } from "./import-crews";
import { ReconcilePanel } from "./reconcile-panel";
import { RegisterGaps } from "./register-gaps";
import { JobStep } from "./job-step";
import { keepJob, keptJob } from "../domain/job";
import { RollbackPanel } from "./rollback-panel";
import { HeldChanges } from "./held-changes";
import { SkippedRows } from "./skipped-rows";

/** What apply wrote. Differences import never writes stay with their own flows (appointment, exit, correction). */
export function DoneStep({ report, runId, planned = [], shellActions = false }: {
  report?: ImportReport;
  runId: string;
  /** The dry run's rows this apply wrote from, when the screen still holds them: their held differences are listed. */
  planned?: readonly ImportRow[];
  /** The Console wizard's action bar carries the restart and roster links, so the result does not repeat them. */
  shellActions?: boolean;
}) {
  const run = useQuery({ ...runQuery(runId), refetchOnMount: "always" });
  // The crews card sits above the gaps and the rollback: they draw with its answer, so it never pushes them down.
  const wholeRun = run.data?.status === "APPLIED" && !run.data.scope_limited;
  const crews = useQuery({ ...crewsQuery(runId), enabled: wholeRun });
  // Opened later (from the import list), the result reads the rows it held back from its finished job, only when it held some.
  const job = useQuery({ ...applyJobQuery(runId), enabled: !report && wholeRun && (run.data?.apply_summary?.skipped ?? 0) > 0 });
  const navigate = useNavigate();
  const { refetch } = run;
  const completed = useCallback(() => void refetch(), [refetch]);
  const restart = useCallback(() => void navigate({ to: "/people/import", search: {} }), [navigate]);
  // The run's result is reached by its address: a job this browser kept for it has nothing left to resume, and kept it
  // would re-attach the next import to this run.
  const finished = run.data !== undefined && (!run.data.apply_job_state || run.data.apply_job_state === "done");
  useEffect(() => {
    if (finished && keptJob()?.runId === runId) keepJob(null);
  }, [finished, runId]);
  if (run.data?.apply_job_state && run.data.apply_job_state !== "done") {
    return <JobStep runId={runId} onDone={completed} onFailed={restart} />;
  }
  return (
    <QueryState q={run}>
    {(r) => {
      if (r.scope_limited) return (
        <Card
          titleId="import-done"
          title={r.apply_summary ? t("importRollback.runs.visible", { count: r.apply_summary.inserted }) : t("importRollback.runs.scoped")}
          tools={!shellActions && <Link to="/people" search={{}} className={buttonClass("secondary")}>{t("import.viewEmployees")}</Link>}
        >
          {r.applied_at && <time dateTime={r.applied_at}>{fmtZonedDateTime(r.applied_at)}</time>}
        </Card>
      );
      const summarySkipped = (r.apply_summary as ImportReport | null | undefined)?.skipped_rows;
      const skippedRows: NonNullable<ImportReport["skipped_rows"]> = report?.skipped_rows ?? job.data?.report?.skipped_rows ?? summarySkipped ?? [];
      return <>
    <section className="card panel" aria-labelledby="import-done">
      <h2 id="import-done" className="panel__title" tabIndex={-1}>{t(r.status === "APPLIED" ? "import.done.title" : "importRollback.run.title")}</h2>
      <SectionHead tools={<EnumValue e={IMPORT_RUN_STATUS} value={r.status} />}>{r.source_filename}</SectionHead>
      <p className="muted">
        {r.applied_at && r.applied_by ? <time dateTime={r.applied_at}>
          {t("importRollback.run.applied", { name: r.applied_by.name ?? r.applied_by.id, at: fmtZonedDateTime(r.applied_at) })}
        </time> : t("importRollback.run.notApplied")}
        {r.apply_summary && <> · {t("import.summary", { inserted: r.apply_summary.inserted, updated: r.apply_summary.updated, skipped: r.apply_summary.skipped })}</>}
      </p>
      {(!shellActions || skippedRows.length > 0) && <div className="form__actions">
        {!shellActions && <Link to="/people/import" search={{}} className="btn" reloadDocument>{t("import.again")}</Link>}
        {skippedRows.length > 0 && (
          <Button
            onClick={() =>
              downloadCsv(
                "employee-import-skipped.csv",
                ["sheet", "row", "source_key", "employee_number", "outcome", "reason_code"],
                skippedRows.map((x) => [
                  x.sheet,
                  x.row,
                  x.source_key,
                  x.employee_number ?? "",
                  x.outcome,
                  x.reason_code ?? "",
                ]),
              )
            }
          >
            {t("import.downloadSkippedCsv", { count: skippedRows.length })}
          </Button>
        )}
        {!shellActions && <Link to="/people" search={{}} className="btn btn--primary">{t("import.viewEmployees")}</Link>}
      </div>}
    </section>
    {r.status === "APPLIED" && <><SkippedRows rows={skippedRows} /><HeldChanges rows={planned} /></>}
    {(r.status !== "APPLIED" || !crews.isPending) && <>
    {r.status === "APPLIED" && <ImportCrews runId={runId} />}
    {report?.register_gaps && <RegisterGaps gaps={report.register_gaps} />}
    {["APPLIED", "ROLLBACK_REQUESTED", "ROLLBACK_RUNNING", "ROLLED_BACK"].includes(r.status) && (
      <RollbackPanel run={r} onChanged={completed}>
        {r.status === "APPLIED" && <ReconcilePanel runId={runId} />}
      </RollbackPanel>
    )}
    </>}
    </>;
    }}
    </QueryState>
  );
}
