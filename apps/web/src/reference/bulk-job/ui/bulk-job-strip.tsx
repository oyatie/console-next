// SPDX-License-Identifier: LicenseRef-Proprietary
import { useReducer, useState } from "react";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Receipt } from "../../../ui/receipt/receipt";
import { StatusDock } from "../../../ui/status-dock/status-dock";
import { downloadCsv } from "../../../lib/csv-download";
import { allRefused, featuredJob, JOB_WORDS, jobActive, jobsQuery, jobText, refusedCsvRows, refusedPages, stopJob, type JobAct } from "../api";
import { BulkJobRefused } from "./bulk-job-refused";
import s from "./bulk-job.module.css";

/** Receipts put away in this tab; a reload shows the last one again until it is a day old. */
const dismissed = new Set<string>();
const DAY_MS = 86_400_000;

/**
 * The line for the caller's working job of one act, or else their newest receipt, read from the server so it survives
 * leaving the screen: its progress and a stop while it works (each batch's live event re-reads it), then its receipt with
 * everyone refused and why. Only a read made for this line is drawn: a cached one may predate a revoked grant.
 * It docks at the foot, so a read that answers after the list never pushes the list down.
 */
export function BulkJobStrip({ of, offered }: { of: JobAct; offered: boolean }) {
  return offered ? <CurrentJob key={of.act} of={of} /> : null;
}

const fresh = { staleTime: 0, refetchOnMount: "always", retry: false } as const;

function CurrentJob({ of }: { of: JobAct }) {
  const [, redraw] = useReducer((n: number) => n + 1, 0);
  const [openedAt] = useState(() => Date.now());
  const jobs = useQuery({ ...jobsQuery(of.act), ...fresh });
  const job = jobs.isSuccess && jobs.isFetchedAfterMount && !jobs.isPlaceholderData ? featuredJob(jobs.data.items) : undefined;
  const active = !!job && jobActive(job);
  const shown = !!job && !dismissed.has(job.id) && (active || openedAt - Date.parse(job.finished_at ?? job.created_at) < DAY_MS);
  const refused = useInfiniteQuery({ ...refusedPages(job?.id ?? ""), ...fresh, enabled: shown && !active && job.refused > 0 });
  const stop = useCommand({ run: (id: string) => stopJob(id), invalidates: ["/api/v1/employees/bulk-jobs"] });
  // The whole refused list as a file, read at the server's largest page, so thousands never take a press per page.
  const [file, setFile] = useState<{ busy: boolean; error?: unknown }>({ busy: false });
  const saveRefused = async (id: string) => {
    setFile({ busy: true });
    try {
      const people = await allRefused(id);
      downloadCsv(`${of.act}-refused-${id.slice(0, 8)}.csv`, [t("people.col.number"), t("people.col.name"), t("crud.bulkJob.refusedWhy")],
        refusedCsvRows(people, of.copy));
      setFile({ busy: false });
    } catch (error) {
      setFile({ busy: false, error });
    }
  };
  if (!shown) return null;
  // Pages read since this line was drawn; a further page keeps the ones in hand while it loads.
  const pages = !active && refused.isSuccess && refused.isFetchedAfterMount ? refused.data.pages : [];
  const people = pages.flatMap((page) => page.items).map((item) => ({ id: item.employee_id, name: item.name ?? "", code: item.code, message: item.message }));
  const errors = <>
    <CommandError error={stop.error} />
    {refused.error ? <CommandError read error={refused.error} /> : null}
    {file.error ? <CommandError read error={file.error} /> : null}
  </>;
  // The receipt stays last: what the job refused lands above it, and the dock grows upward without moving its button.
  return (
    <StatusDock>
      <div className="stack">
        {errors}
        {people.length ? (
          <Card>
            <BulkJobRefused refused={people} total={job.refused} copy={of.copy} />
            <div className="row">
              {refused.hasNextPage ? (
                <Button variant="ghost" className={s.more} aria-disabled={refused.isFetchingNextPage || undefined} onClick={() => { if (!refused.isFetchingNextPage) void refused.fetchNextPage(); }}>
                  {t("crud.bulkJob.refusedMore", { shown: people.length, total: job.refused })}
                </Button>
              ) : null}
              <Button variant="ghost" aria-disabled={file.busy || undefined} onClick={() => { if (!file.busy) void saveRefused(job.id); }}>
                {t("crud.bulkJob.refusedCsv", { count: job.refused })}
              </Button>
            </div>
          </Card>
        ) : null}
        {active ? (
          // The server's own progress, not a request in flight: nothing here is resent under a key. It takes the
          // receipt's shape (message, time, action), so the receipt that replaces it moves nothing.
          <Receipt state="sending" message={jobText(job, of.copy)} meta={<time dateTime={job.started_at ?? job.created_at}>{fmtDateTime(job.started_at ?? job.created_at)}</time>}
            actions={<Button variant="secondary" aria-disabled={job.state === "stopping" || stop.isPending || undefined} onClick={() => { if (job.state !== "stopping") stop.mutate(job.id); }}>{t(JOB_WORDS[of.copy].stop)}</Button>} />
        ) : (
          <Receipt state="recorded" message={jobText(job, of.copy)} meta={<time dateTime={job.finished_at ?? job.created_at}>{fmtDateTime(job.finished_at ?? job.created_at)}</time>} actions={<Button variant="ghost" onClick={() => (dismissed.add(job.id), redraw())}>{t("uiReceipt.dismiss")}</Button>} />
        )}
      </div>
    </StatusDock>
  );
}
