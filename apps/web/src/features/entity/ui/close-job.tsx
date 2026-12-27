import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { Banner } from "../../../ui/banner/banner";
import { Chip } from "../../../ui/chip";
import { WORKPLACE_CLOSE_STATE } from "../../../lib/labels";
import { todayKst } from "../../../lib/pure/today";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import type { CloseJob, ClosePlanView } from "../../../reference/close/api";
import { jobCounts } from "../../../reference/close/domain/plan";
import { refusedLines, subjectName, whyText, type CloseRefusal } from "../../../reference/close/present";
import css from "../../../reference/org/ui/structure.module.css";

/**
 * The close job: the receipt after planning and what a reopened sheet shows while one is open (SCHEDULED, or WAITING
 * for the exit it opened or the group transfer it recorded). Says what it will do or did, who is still waited for (with the
 * exits list and the group transfers), why a failed one could not be applied, and what stays of it.
 */
export function CloseJobPanel({ job, view }: { job: CloseJob; view: ClosePlanView }) {
  const date = fmtDate(job.closed_on);
  const waiting = job.lines.filter((l) => l.action === "EXIT" && !l.done);
  const groups = job.lines.filter((l) => l.action === "GROUP_TRANSFER" && !l.done);
  const failure = job.failure as { code?: string; refusals?: CloseRefusal[] } | null;
  const refusals = failure?.refusals ?? [];
  return (
    <section className={css.stack} aria-labelledby="close-job" role="status">
      <h3 id="close-job" className={css.secH}>
        <Chip tone={WORKPLACE_CLOSE_STATE.tone?.[job.state]}>{t(`workplace.close.job.${job.state}`, { date })}</Chip>
      </h3>
      <p>{t("workplace.close.job.lines", jobCounts(job.lines))}</p>
      {(job.state === "WAITING" || job.state === "SCHEDULED") && waiting.length > 0 && (
        <>
          <p className="row">
            {t("workplace.close.job.waitingOn", { count: waiting.length })}
            <Link to="/people/exits" search={{ status: "open" }}>{t("workplace.close.job.exits")}</Link>
          </p>
          {/* move-29, company-34: each closure exit this close opened, by name, linked to its exit case. */}
          <ul className={css.list} aria-label={t("workplace.close.job.waitingList")}>
            {waiting.slice(0, 50).map((l) => (
              <li key={l.employee_id ?? l.exit_case_id}>
                {l.exit_case_id ? <Link to="/people/exits/$id" params={{ id: l.exit_case_id }}>{subjectName(view, l)}</Link> : subjectName(view, l)}
              </li>
            ))}
          </ul>
        </>
      )}
      {(job.state === "WAITING" || job.state === "SCHEDULED") && groups.length > 0 && (
        <>
          <p>{t("workplace.close.job.groupWaiting", { count: groups.length })}</p>
          {/* Each group transfer this close recorded, by name, linked to the sending entity's settlement it opened. */}
          <ul className={css.list}>
            {groups.slice(0, 50).map((l) => (
              <li key={l.employee_id ?? l.lifecycle_event_id}>
                {l.exit_case_id ? <Link to="/people/exits/$id" params={{ id: l.exit_case_id }}>{subjectName(view, l)}</Link> : subjectName(view, l)}
              </li>
            ))}
          </ul>
        </>
      )}
      {job.state === "FAILED" && <Refused view={view} refusals={refusals} past={job.closed_on < todayKst()} code={failure?.code ?? ""} plan={job.lines} />}
    </section>
  );
}

/**
 * What refused a close, each line with the ways that help beside it, each in a tab of its own: a plan on the sheet is not
 * saved yet. With `code` it is a planned close that failed, with the lines of its `plan`, and has to be planned again;
 * without, it answers a press and is read out.
 */
export function Refused({ view, refusals, past = false, code, plan = [] }: { view: ClosePlanView; refusals: readonly CloseRefusal[]; past?: boolean; code?: string; plan?: CloseJob["lines"] }) {
  const access = useQuery({ ...myAccessQuery, refetchOnMount: false }).data;
  const unlocks = !!access && accessRefusal(access, operationAccess["GET /api/v1/period-locks"]) === null;
  const lines = refusedLines(refusals, unlocks, past);
  const named = lines.filter((l) => !l.subject).length;
  // Exits and group transfers are recorded when a close is planned and may have taken effect, whatever `done` says; only a
  // close without them is applied or refused in one go.
  const all = jobCounts(plan);
  const done = jobCounts(plan.filter((l) => l.done));
  const kept = { ...all, moves: done.moves, units: done.units };
  const stays = all.exits + all.groups > 0 ? (["moves", "units", "exits", "groups"] as const).filter((k) => (k === "moves" ? all : kept)[k] > 0) : [];
  const head = code && (named > 0 ? t("workplace.close.job.failure", { count: named }) : lines.length === 0 && whyText(code));
  const own = { target: "_blank", rel: "noopener noreferrer", className: "link" };
  return (
    <Banner tone="danger" live={code === undefined ? "polite" : undefined} title={head}>
      {lines.length > 0 && <ul className={css.list}>
        {lines.map((l) => (
          <li key={`${l.employee_id ?? l.org_unit_id}${l.why}`} className="row">
            {t("workplace.close.refusedLine", { who: subjectName(view, l), why: l.why })}
            {unlocks && !past && l.locks.map((p) => <Link key={p.lock} {...own} to="/people/period-locks" search={{ unlock: p.lock }}>{t("periodLocks.unlockOne", p)}</Link>)}
            {l.exit && <Link {...own} to="/people/exits/$id" params={{ id: l.exit }}>{t("workplace.close.exitOf", { name: subjectName(view, l) })}</Link>}
          </li>
        ))}
      </ul>}
      {stays.length > 0 && <ul className={css.list}>{stays.map((k) => <li key={k}>{t(`workplace.close.job.kept.${k}`, { count: kept[k] })}</li>)}</ul>}
      {code !== undefined && <p>{t(stays.length > 0 ? "workplace.close.job.planRest" : "workplace.close.job.unchanged")}</p>}
    </Banner>
  );
}
