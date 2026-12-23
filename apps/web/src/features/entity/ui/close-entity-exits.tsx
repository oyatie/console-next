import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { retirementDate } from "../../../lib/pure/employment";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { LocalRefusal } from "../../../lib/refusal";
import { todayKst } from "../../../lib/pure/today";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { ChoiceField } from "../../../ui/choice/choice-field";
import { DateField } from "../../../ui/date/date-field";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { CLOSE_READS, entityEndQuery, entityPeopleQuery, submitCloseExits } from "../../../reference/close/api";
import { incompleteJob, jobActive, jobRefusalText, jobText, untilEnded, type BulkJob } from "../../../reference/bulk-job/api";
import { settleBy } from "../../../reference/close/domain/plan";
import css from "../../../reference/org/ui/structure.module.css";

/**
 * Closing a legal entity that still employs people (company-18): they all leave first, and this opens their exits here,
 * filtered to this entity, with one last working day and the reason (business closure or insolvency) — no trip to the
 * unfiltered roster. Each exit then goes the usual way (its confirmation and final settlement).
 */
export function EntityExits({ entityId, count }: { entityId: string; count: number }) {
  const q = useQuery(entityPeopleQuery(entityId));
  const [date, setDate] = useState("");
  const [reason, setReason] = useState<string | null>(null);
  const people = q.isSuccess && !q.isPlaceholderData ? q.data.items : undefined;
  // One job for everyone, any number. The close goes on once everyone is reached, so the command lasts until the job
  // ends and then re-reads what the close shows; the line follows the job meanwhile.
  const [reviewed, setReviewed] = useState<string>();
  const stamp = q.data?.roster_stamp;
  // The roster the first choice was made on; a choice made before the people read landed takes the roster it shows.
  if (!reviewed && stamp && (date || reason)) setReviewed(stamp);
  const changed = !!people && (!stamp || people.length !== q.data?.total || (!!reviewed && stamp !== reviewed));
  const [seen, setSeen] = useState<BulkJob | null>(null);
  const run = useCommand({
    run: async (_: void, key: string) => {
      // Once sent, the job is everyone's: pressing again follows the same job, never reports the same people twice.
      if (seen && jobActive(seen)) return untilEnded(seen, setSeen);
      const job = await submitCloseExits(entityId, people!.length, reviewed!, { date, reason: reason!, note: t("entityRecordClose.exits.note") }, key);
      setSeen(job);
      return untilEnded(job, setSeen);
    },
    invalidates: CLOSE_READS,
  });
  const job = run.data ?? seen;
  // Drawn at once with the count the record already holds, so the people read landing moves nothing (layout shift).
  if (people && !people.length && !job) return null;
  const ready = Boolean(date && reason && reviewed && !changed && people?.length && !q.isFetching);
  const resume = job && jobActive(job);
  const startOver = async () => {
    // A terminal job has a final receipt. Require a fresh roster and another explicit decision.
    if (!(await q.refetch()).isSuccess) return;
    run.reset();
    setSeen(null);
    setReviewed(undefined);
    setDate("");
    setReason(null);
  };
  const label = t("entityRecordClose.exits.submit", { count: people?.length ?? count });
  return (
    <section className={css.stack} aria-label={t("entityRecordClose.peopleFix")}>
      {(!job && !run.isPending) && <>
      <DateField label={t("entityRecordClose.exits.lastDay")} required value={date} onChange={setDate} today={todayKst()} />
      <ChoiceField
        label={t("entityRecordClose.exits.reason")}
        required
        options={[{ value: "CLOSURE", label: t("entityRecordClose.exits.closure") }, { value: "INSOLVENCY", label: t("entityRecordClose.exits.insolvency") }]}
        value={reason}
        onChange={setReason}
      />
      </>}
      <CommandError error={q.error} />
      <CommandError error={changed && !job ? new LocalRefusal(t("common.failed.code.bulk_selection_changed")) : null} />
      {/* A row keeps the canonical button its own width (company-14: the stack stretched it to a full-width bar). */}
      <div className="row">
        {(job ? incompleteJob(job) : changed) ? (
          <Button variant="secondary" onClick={startOver} disabled={run.isPending || q.isFetching}>{t("entityRecordClose.exits.restart")}</Button>
        ) : resume || (!job && ready) ? (
          <Button onClick={() => run.mutate(undefined)} disabled={run.isPending}>{resume ? t("entityRecordClose.exits.resume") : label}</Button>
        ) : job ? null : (
          <DisabledReason control={(p) => <Button {...p}>{label}</Button>} reason={t("entityRecordClose.exits.need")} />
        )}
      </div>
      <CommandError error={run.error} own={(code) => jobRefusalText("crud.bulkExit", code)} />
      {job && (
        // The job's progress, then its counts; who was refused, and why, is on the roster's line for the same job.
        <div className={css.stack}>
          <span role="status">{jobText(job, "crud.bulkExit")}</span>
          <Link to="/people/exits" search={{ status: "open" }} className={buttonClass("ghost", { size: "sm" })}>{t("entityRecordClose.exits.list")}</Link>
        </div>
      )}
    </section>
  );
}

/** The exits still open for anyone placed at this legal entity, each with its final-settlement deadline (company-52). */
export function OpenEntityExits({ entityId }: { entityId: string }) {
  const q = useQuery(entityEndQuery(entityId));
  const cases = q.data?.open_exit_cases ?? [];
  if (!cases.length) return null;
  return (
    <section className={css.stack} aria-labelledby="entity-open-exits">
      <h3 id="entity-open-exits" className={css.secH}>{t("entityRecordClose.cases", { count: cases.length })}</h3>
      <ul className={css.list}>
        {cases.map((c) => (
          <li key={c.case_id}>
            <Link to="/people/exits/$id" params={{ id: c.case_id }} className={buttonClass("ghost", { size: "sm" })}>
              {t("entityRecordClose.case", { name: c.employee_name, date: fmtDate(retirementDate(c.effective_exit_date)), due: fmtDate(settleBy(c.effective_exit_date)) })}
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}
