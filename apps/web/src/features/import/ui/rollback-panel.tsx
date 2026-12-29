// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState, type ReactNode } from "react";
import { Link } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";

import { isMessageId, t } from "@console/i18n";
import { fmtZonedDateTime } from "@console/i18n/format";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { Denied } from "../../../lib/react/denied";
import { QueryState } from "../../../lib/react/query-state";
import { Button } from "../../../ui/button/button";
import { Checks } from "../../../ui/choice/checks";
import { ReasonField } from "../../../ui/reason/reason-field";
import { reasonProblem, type Reason } from "../../../ui/reason/reason";
import { RollbackBlockers } from "../../../reference/import/ui/rollback-blockers";
import { ApiError, assertBoundPasskey, NOTE_MAX, OTHER, rollbackPreviewQuery, requestRollback, ROLLBACK_REASONS, rollbackReasonsQuery, type ImportRun, type RollbackPreview } from "../api";
import { fieldLabel, importError, reasonLabel, routeLabel, shown } from "../present";
import s from "./import.module.css";

const effectLabel = (effect: string) => {
  const id = `importRollback.effect.${effect}`;
  return isMessageId(id) ? t(id) : effect;
};
const value = (v: unknown) => shown(v == null ? null : typeof v === "string" ? v : JSON.stringify(v));

function RollbackStatus({ status, run }: { status: ImportRun["status"]; run?: ImportRun }) {
  return <p role="status">
    {t(status === "ROLLED_BACK" ? "importRollback.done" : status === "ROLLBACK_RUNNING" ? "importRollback.running" : "importRollback.wait")}
    {run?.rolled_back_at && run.rolled_back_by && <> · {t("importRollback.completedAt", { name: run.rolled_back_by.name ?? run.rolled_back_by.id, at: fmtZonedDateTime(run.rolled_back_at) })}</>}
    {run?.rollback.pending_request && <> · {t("importRollback.requestedAt", { at: fmtZonedDateTime(run.rollback.pending_request.created_at) })}</>}
  </p>;
}

/** Whose own line stayed, for whoever has to change it. */
export function Left({ people }: { people: ImportRun["rollback"]["left"] }) {
  if (!people?.length) return null;
  return <>
    <h3>{t("importRollback.left")}</h3>
    <ul className={s.lines}>
      {people.map((p) => <li key={p.id}><Link to="/people/$id" params={{ id: p.id }} search={{}}>{p.name ?? p.id}</Link></li>)}
    </ul>
  </>;
}

/** The server's inverse plan is acknowledged before its digest is submitted. */
export function RollbackPanel({ run, onChanged, children }: { run: ImportRun; onChanged: () => void; children?: ReactNode }) {
  const canPreview = run.allowed.includes("preview_rollback");
  const preview = useQuery({
    ...rollbackPreviewQuery(run.id), enabled: canPreview, retry: false,
    staleTime: 0, refetchOnMount: "always",
  });
  // The answer stands until the run reads again: a plan re-read that is refused or changed would otherwise drop the
  // form, and the answer with it, while the run still reads applied.
  const [answer, setAnswer] = useState<{ status: ImportRun["status"]; run: ImportRun } | null>(null);
  const answered = answer?.run === run ? answer.status : undefined;
  const pending = Boolean(answered) || run.status === "ROLLBACK_REQUESTED" || run.status === "ROLLBACK_RUNNING" || Boolean(run.rollback.pending_request);
  const closed = run.rollback.refusal_code === "import_rollback_window_closed" || (preview.error instanceof ApiError && preview.error.code === "import_rollback_window_closed");
  return <>
    <section className="card panel form" aria-labelledby="import-rollback">
      <h2 id="import-rollback" className="panel__title">{t("importRollback.title")}</h2>
      <p className="muted">{t("importRollback.kept")}</p>
      {run.status === "ROLLED_BACK" || pending ? <>
        <RollbackStatus status={answered ?? run.status} run={run} />
        <Left people={run.rollback.left} />
      </> : <>
        {(closed || run.rollback.window_until) && <p>
          {closed && t("importRollback.closed")}
          {run.rollback.window_until && <> {t("importRollback.until", { until: fmtZonedDateTime(run.rollback.window_until), days: run.rollback.window_days })}</>}
        </p>}
        {closed ? <>
          <Link to="/people" search={{}}>{t("importRollback.openPeople")}</Link>
        </> : run.rollback.refusal_code ? <CommandError error={new ApiError(409, run.rollback.refusal_code, run.rollback.refusal_code)} own={importError} /> : canPreview ? <QueryState q={preview} own={importError}>
          {(plan) => <Execute key={plan.preview_digest} run={run} plan={plan} onChanged={onChanged} onAnswered={(status) => setAnswer({ status, run })} />}
        </QueryState> : preview.error ? <QueryState q={{ ...preview, data: undefined }} own={importError}>{() => null}</QueryState> : null}
      </>}
      {run.rollback.job?.error && <CommandError error={new ApiError(run.rollback.job.error.status, run.rollback.job.error.code, run.rollback.job.error.message)} own={importError} />}
    </section>
    {/* The inverse plan can span many rows. Mount the following review below its first settled read. */}
    {(!canPreview || !preview.isPending) && children}
  </>;
}

const REMOVED = [
  ["legal_entities", "importRollback.removes.legalEntities"],
  ["workplaces", "importRollback.removes.workplaces"],
  ["departments", "importRollback.removes.departments"],
] as const;

/** During setup, the organisation the import created goes with its people. */
export function Removes({ removes }: { removes: NonNullable<RollbackPreview["removes"]> }) {
  const lines = REMOVED.filter(([kind]) => removes[kind].length > 0);
  if (lines.length === 0) return null;
  // The server lists only records nobody who stays is placed in, so each line says what goes.
  return <ul className={s.lines} aria-label={t("importRollback.removes")}>
    {lines.map(([kind, id]) => <li key={kind}>{t(id, { names: removes[kind].map((r) => r.name).join(", ") })}</li>)}
  </ul>;
}

/** What the import created and the rollback leaves, with the people placed there who keep it. */
export function Stays({ stays }: { stays: NonNullable<RollbackPreview["stays"]> }) {
  return <ul className={s.lines} aria-label={t("importRollback.staysLabel")}>
    {stays.map(({ kind, records, people, held_by }) => <li key={kind}>
      {t(`importRollback.stays.${kind}`, { names: records.map((r) => r.name).join(", ") })} · {people > 0
        ? t("importRollback.stays.people", { people, names: [...held_by, ...(people > held_by.length ? ["…"] : [])].join(", ") })
        : t("importRollback.stays.changed")}
    </li>)}
  </ul>;
}

/** One person the undo puts back; the reader's own line stays, with the values it keeps. */
export function Restored({ row, own = false }: { row: RollbackPreview["rows"][number]; own?: boolean }) {
  return <section aria-label={row.employee_number ?? row.employee_id}>
    <h4><Link to="/people/$id" params={{ id: row.employee_id }} search={{}}>{row.employee_number ?? t("import.rows.unnumbered")}</Link></h4>
    <ul className={s.lines}>
      {own && <li className={s.held}>{routeLabel("own_record")}</li>}
      {row.fields.map((field) => <li key={field.field}>{own
        ? t("importRollback.stays", { field: fieldLabel(field.field), value: value(field.current) })
        : t("import.rows.change", { field: fieldLabel(field.field), before: value(field.current), after: field.field === "home_branch_id" ? t("importRollback.branchUnset") : value(field.before) })}</li>)}
      {!own && row.effects.filter((effect) => effect !== "ledger" && effect !== "head_settled" && effect !== "home_branch_set").map((effect) => <li key={effect}>{t("importRollback.removeEffect", { effect: effectLabel(effect) })}</li>)}
    </ul>
  </section>;
}

export function Execute({ run, plan, onChanged, onAnswered }: { run: ImportRun; plan: RollbackPreview; onChanged: () => void; onAnswered: (status: ImportRun["status"]) => void }) {
  const reasons = useQuery({ ...rollbackReasonsQuery, enabled: plan.mode !== "SETUP" });
  const [reason, setReason] = useState<Reason>({ code: null, memo: "" });
  const [acknowledged, setAcknowledged] = useState<string[]>([]);
  const send = useCommand({
    run: async (_: void, key: string) => {
      const step_up = plan.basis === "STEP_UP" ? await assertBoundPasskey("EXCEPTION_DECIDE", run.id, plan.preview_digest) : undefined;
      return requestRollback(run.id, {
        preview_digest: plan.preview_digest,
        acknowledged: acknowledged.includes("acknowledged"),
        ...(plan.mode !== "SETUP" ? { reason_code: reason.code!, note: reason.memo.trim() || null } : {}),
        step_up,
      }, key);
    },
    invalidates: ["/api/v1/employee-import-runs"],
    announce: (out) => t(out.status === "ROLLED_BACK" ? "importRollback.done" : out.status === "ROLLBACK_RUNNING" ? "importRollback.running" : "importRollback.wait"),
    onSuccess: (out) => {
      onAnswered(out.status);
      onChanged();
    },
  });
  if (send.error instanceof ApiError && send.error.status === 403) return <Denied error={send.error} />;
  const blocked = plan.blockers.length > 0;
  const allowed = plan.allowed.includes("rollback");
  const voided = plan.rows.filter((r) => r.inserted);
  const restored = plan.rows.filter((r) => !r.inserted);
  // Nothing but one's own line: somebody else takes the import back.
  const onlyOwn = plan.rows.length === 0 && Boolean(plan.own_rows?.length);
  const reasonMissing = plan.mode !== "SETUP" && Boolean(reasonProblem(reason, OTHER));
  const disabled = !allowed || !acknowledged.includes("acknowledged") || reasonMissing || send.isPending;
  return <>
    {!onlyOwn && <h3>{t("importRollback.counts", { inserted: voided.length, updated: restored.length })}</h3>}
    {/* A person the run registered is voided whole: one line for all, each one listed behind it. */}
    {voided.length > 0 && <details>
      <summary>{t("importRollback.voidList", { count: voided.length })}</summary>
      <ul className={s.lines}>
        {voided.map((row) => <li key={row.employee_id}><Link to="/people/$id" params={{ id: row.employee_id }} search={{}}>{row.employee_number ?? t("import.rows.unnumbered")}</Link></li>)}
      </ul>
    </details>}
    {restored.map((row) => <Restored key={row.employee_id} row={row} />)}
    {plan.own_rows?.map((row) => <Restored key={row.employee_id} row={row} own />)}
    {plan.removes && <Removes removes={plan.removes} />}
    {plan.stays && plan.stays.length > 0 && <Stays stays={plan.stays} />}
    {blocked && <>
      <p role="alert">{t("importRollback.blocked")}</p>
      <RollbackBlockers blockers={plan.blockers} />
    </>}
    {allowed && <>
      {plan.mode !== "SETUP" && <QueryState q={reasons}>
        {(data) => <ReasonField label={t("importRollback.reason")} codes={data.items.filter((r) => r.active).map((r) => ({ code: r.code, label: reasonLabel(ROLLBACK_REASONS, r) }))} other={OTHER} value={reason} onChange={setReason} memoMax={NOTE_MAX} />}
      </QueryState>}
      <Checks label={t("importRollback.acknowledge")} items={[{ id: "acknowledged", label: t("importRollback.acknowledged") }]} value={acknowledged} onChange={setAcknowledged} isDisabled={send.isPending} />
    </>}
    <CommandError error={send.error} own={importError} />
    {!onlyOwn && <div className={s.bar}><Button variant="primary" disabled={disabled} onClick={() => send.mutate(undefined)}>{t(plan.basis === "SECOND_PERSON" ? "importRollback.request" : plan.basis === "STEP_UP" ? "importRollback.stepUp" : "importRollback.execute")}</Button></div>}
  </>;
}
