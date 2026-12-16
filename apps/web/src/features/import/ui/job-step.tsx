import { useEffect, useRef } from "react";
import { Link } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { isMessageId, t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { Banner } from "../../../ui/banner/banner";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { buttonClass } from "../../../ui/button/button-class";
import { applyJobQuery } from "../api";
import type { ApplyJob, ImportReport } from "../domain/contract";
import { keepJob, share } from "../domain/job";
import { importError } from "../present";
import { isAnswer } from "../../../lib/react/query-defaults";
import { readFailureText } from "../../../lib/refusal";
import { useLandRail } from "../../../lib/react/command";

/** Why a job failed, in words (nothing was written by a failed job's refusal; the dry run is run again). */
const failedWhy = (code?: string) => (code && isMessageId(`importJob.error.${code}`) ? t(`importJob.error.${code}` as "importJob.error.apply_interrupted") : (code && importError(code)) || t("importJob.error.other"));

/**
 * The apply as a job (r3:hire-02, records-15, worst-case-15, EMP-E12-jobs): the server writes the approved dry run
 * while this shows how far it is, read again on each `import_run` frame of the event stream (never polled, #27).
 * The page may be left: coming back to the import re-attaches here. Done hands the report to the done step, so the
 * migration check always follows; a failed job says why and goes back to the dry run.
 */
export function JobStep({ runId, onDone, onFailed }: { runId: string; onDone: (r: ImportReport) => void; onFailed: () => void }) {
  const q = useQuery({ ...applyJobQuery(runId), refetchOnMount: "always" });
  const job = q.data as ApplyJob | undefined;
  const landRail = useLandRail();
  const landing = useRef<string | null>(null);
  useEffect(() => {
    if (job?.state === "done" && job.report && landing.current !== runId) {
      landing.current = runId;
      keepJob(null);
      const report = job.report;
      // The job's end is the apply's result: the menu entries it made ready (근태 once people exist) land with the report,
      // as a command's do, instead of moving the menu at the next screen.
      void landRail(["/api/v1/onboarding/modules"]).then(() => onDone(report));
    }
    if (job?.state === "failed") keepJob(null);
  }, [job, onDone, landRail, runId]);
  // No job for the kept run (another tenant's, or never started): the server's refusal says so, and only that lets
  // it go. A fault (5xx, network, throttle, deadline) keeps following the job: the screen offers a retry.
  const missing = isAnswer(q.error) && ![408, 429].includes(q.error.status);
  useEffect(() => void (missing && (keepJob(null), onFailed())), [missing, onFailed]);
  const pct = Math.round((job ? share(job) : 0) * 100);
  const failed = job?.state === "failed";
  // A failed job goes back to the dry run; a fault reading the job says so over its progress and reads it again.
  const fault = q.isError && !missing;
  return (
    <Card titleId="import-job" title={failed ? undefined : t("importJob.title")} label={t("importJob.failed")}>
      {(failed || fault) && (
        <Banner
          tone={failed ? "danger" : "warn"}
          live={failed ? "assertive" : "polite"}
          title={failed ? t("importJob.failed") : undefined}
          actions={failed ? <Button variant="primary" onClick={onFailed}>{t("importJob.back")}</Button> : <Button onClick={() => void q.refetch()}>{t("common.retry")}</Button>}
        >
          {failed ? failedWhy(job?.error?.code) : readFailureText(q.error)}
        </Banner>
      )}
      {!failed && (
        <>
          <p>{t(`importJob.state.${job?.state === "applying" || job?.state === "settling" ? job.state : "queued"}`)}</p>
          <p className="muted num" role="progressbar" aria-label={t("importJob.title")} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct}>
            {t("importJob.rows", { done: fmtNumber(job?.done ?? 0), total: fmtNumber(job?.total ?? 0) })}
          </p>
          <p className="muted">{t("importJob.leave")}</p>
          <div className="form__actions">
            <Link to="/people" search={{}} className={buttonClass("ghost")}>{t("importJob.toRoster")}</Link>
          </div>
        </>
      )}
    </Card>
  );
}
