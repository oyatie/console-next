// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { codeText } from "../../../lib/labels";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { Dialog } from "../../../ui/dialog";
import { SETUP_READS, startOver, startOverQuery, type StartOverCounts, type StartOverJob } from "../api";
import { onboardingError } from "../present";

/**
 * Start over, setup only (the caller renders it before go-live): one dialog names what goes and what stays, with one
 * destructive button and no typed name, because everything it removes can be entered or imported again. The job's
 * progress shows in the same dialog; the dialog reads nothing until it opens.
 */
export function StartOver() {
  const [open, setOpen] = useState(false);
  return (
    <div className="row wrap">
      <Button onClick={() => setOpen(true)}>{t("setup.startOver.open")}</Button>
      {open && <StartOverDialog onClose={() => setOpen(false)} />}
    </div>
  );
}

/** What starting over removes now, and what stays. */
function removes(c: StartOverCounts): string[] {
  return [
    t("setup.startOver.runs", { count: c.runs }),
    t("setup.startOver.people", { count: c.people }),
    t("setup.startOver.structure", { entities: c.legal_entities, workplaces: c.workplaces, departments: c.departments }),
    t("setup.startOver.kept"),
  ];
}

/** Where a job stands: its progress while queued, then how it ended. */
function standing(job: StartOverJob): string {
  if (job.state === "done") return t("setup.startOver.done");
  if (job.state === "failed") return codeText(`common.failed.code.${job.error?.code ?? ""}`, t("setup.startOver.failed"));
  return t("setup.startOver.running", {
    runs: job.progress.runs, runsTotal: job.counts.runs, people: job.progress.people, peopleTotal: job.counts.people,
  });
}

export function StartOverDialog({ onClose }: { onClose: () => void }) {
  const [started, setStarted] = useState<string>();
  const read = useQuery({
    ...startOverQuery,
    refetchOnMount: "always",
    refetchInterval: (q) => (q.state.data?.job?.state === "queued" ? 1000 : false),
  });
  const run = useCommand({ run: () => startOver(), onSuccess: (job) => setStarted(job.id) });
  // The job ends after the request: the setup reads are refreshed then, through the command path.
  const { mutate: refresh } = useCommand({ run: () => Promise.resolve(), invalidates: SETUP_READS });
  const job = read.data?.job;
  // A job still running, or the one this dialog started; an older finished job is not this dialog's news.
  const shown = job && (job.state === "queued" || job.id === started) ? job : undefined;
  const ended = shown?.state === "done";
  useEffect(() => {
    if (ended) refresh(undefined);
  }, [ended, refresh]);
  return (
    <Dialog open read title={t("setup.startOver.title")} onClose={onClose}>
      <QueryState q={read} own={onboardingError}>
        {(view) => (
          <ul data-start-over>
            {(shown ? [standing(shown)] : removes(view.counts)).map((line) => <li key={line}>{line}</li>)}
          </ul>
        )}
      </QueryState>
      <CommandError error={run.error} own={onboardingError} />
      <div className="form__actions">
        <Button onClick={onClose}>{t("common.back")}</Button>
        {!shown && read.data && (
          <Button variant="danger" disabled={run.isPending} onClick={() => run.mutate(undefined)}>{t("setup.startOver.confirm")}</Button>
        )}
      </div>
    </Dialog>
  );
}
