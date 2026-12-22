// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { codeText } from "../../../lib/labels";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { startOver, startOverQuery, type StartOverCounts, type StartOverJob } from "../api";
import { onboardingError } from "../present";

/**
 * Start over, setup only (the caller renders it before go-live): one dialog with the counts and one destructive button,
 * no typed name, because everything it removes can be entered or imported again. Once started, the dialog closes and
 * the job's standing shows beside the button as text. The request answers when the job ends or after ten seconds with
 * it still running. Nothing is read until the dialog opens.
 */
export function StartOver() {
  const [open, setOpen] = useState(false);
  const [started, setStarted] = useState<string>();
  return (
    <div className="row wrap">
      <Button onClick={() => setOpen(true)}>{t("setupStartOver.open")}</Button>
      {started && <StartOverStanding id={started} />}
      {open && <StartOverDialog onClose={() => setOpen(false)} onStarted={(id) => { setStarted(id); setOpen(false); }} />}
    </div>
  );
}

/** What starting over removes now. */
function removes(c: StartOverCounts): string[] {
  return [
    t("setupStartOver.runs", { count: c.runs }),
    t("setupStartOver.people", { count: c.people }),
    t("setupStartOver.structure", { entities: c.legal_entities, workplaces: c.workplaces, departments: c.departments }),
  ];
}

/** Where a job stands: its progress while queued, then how it ended. */
function standing(job: StartOverJob): string {
  if (job.state === "done") return t("setupStartOver.done");
  if (job.state === "failed") return codeText(`common.failed.code.${job.error?.code ?? ""}`, t("setupStartOver.failed"));
  return t("setupStartOver.running", {
    runs: job.progress.runs, runsTotal: job.counts.runs, people: job.progress.people, peopleTotal: job.counts.people,
  });
}

/** The started job's standing, read again when the request answers. */
export function StartOverStanding({ id }: { id: string }) {
  const job = useQuery(startOverQuery).data?.job;
  return <div role="status" data-start-over-standing>{job?.id === id ? standing(job) : null}</div>;
}

export function StartOverDialog({ onClose, onStarted }: { onClose: () => void; onStarted: (id: string) => void }) {
  const read = useQuery({ ...startOverQuery, refetchOnMount: "always" });
  // Every read changes, and this tab's own write hides the job's tenant-wide change hint from it: it re-reads them all.
  // The request carries the counts shown; counts that changed meanwhile are refused (409), which re-reads them here.
  const run = useCommand({ run: (shown: StartOverCounts) => startOver(shown), invalidates: ["/api/v1"], onSuccess: (job) => onStarted(job.id) });
  return (
    <Dialog open read title={t("setupStartOver.title")} onClose={onClose}>
      <QueryState q={read} own={onboardingError}>
        {(view) => (
          <ul data-start-over>
            {removes(view.counts).map((line) => <li key={line}>{line}</li>)}
          </ul>
        )}
      </QueryState>
      <CommandError error={run.error} own={onboardingError} />
      <div className="form__actions">
        <Button onClick={onClose}>{t("common.back")}</Button>
        <Button variant="danger" disabled={run.isPending || !read.data || read.isFetching} onClick={() => read.data && run.mutate(read.data.counts)}>{t("setupStartOver.confirm")}</Button>
      </div>
    </Dialog>
  );
}
