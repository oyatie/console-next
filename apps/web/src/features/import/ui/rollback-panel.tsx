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
import { Table } from "../../../ui/table";
import { ApiError, assertBoundPasskey, NOTE_MAX, OTHER, rollbackPreviewQuery, requestRollback, ROLLBACK_REASONS, rollbackReasonsQuery, type ImportRun, type RollbackPreview } from "../api";
import { fieldLabel, importError, reasonLabel, shown } from "../present";
import s from "./import.module.css";

const label = (group: "effect" | "blocker", code: string) => {
  const id = `importRollback.${group}.${code}`;
  return isMessageId(id) ? t(id) : code;
};
const value = (v: unknown) => shown(v == null ? null : typeof v === "string" ? v : JSON.stringify(v));

function RollbackStatus({ status, run }: { status: ImportRun["status"]; run?: ImportRun }) {
  return <p role="status">
    {t(status === "ROLLED_BACK" ? "importRollback.done" : status === "ROLLBACK_RUNNING" ? "importRollback.running" : "importRollback.wait")}
    {run?.rolled_back_at && run.rolled_back_by && <> · {t("importRollback.completedAt", { name: run.rolled_back_by.name ?? run.rolled_back_by.id, at: fmtZonedDateTime(run.rolled_back_at) })}</>}
    {run?.rollback.pending_request && <> · {t("importRollback.requestedAt", { at: fmtZonedDateTime(run.rollback.pending_request.created_at) })}</>}
  </p>;
}

type RollbackInput = { plan: RollbackPreview; acknowledged: boolean; reason: Reason };
const useRollback = (run: ImportRun, onChanged: () => void) => useCommand({
  run: async ({ plan, acknowledged, reason }: RollbackInput, key: string) => {
    const step_up = plan.basis === "STEP_UP" ? await assertBoundPasskey("EXCEPTION_DECIDE", run.id, plan.preview_digest) : undefined;
    return requestRollback(run.id, {
      preview_digest: plan.preview_digest,
      acknowledged,
      ...(plan.mode !== "SETUP" ? { reason_code: reason.code!, note: reason.memo.trim() || null } : {}),
      step_up,
    }, key);
  },
  invalidates: ["/api/v1/employee-import-runs"],
  announce: (out) => t(out.status === "ROLLED_BACK" ? "importRollback.done" : out.status === "ROLLBACK_RUNNING" ? "importRollback.running" : "importRollback.wait"),
  onSuccess: onChanged,
});

/** The server's inverse plan is acknowledged before its digest is submitted. */
export function RollbackPanel({ run, onChanged, children }: { run: ImportRun; onChanged: () => void; children?: ReactNode }) {
  const canPreview = run.allowed.includes("preview_rollback");
  const preview = useQuery({
    ...rollbackPreviewQuery(run.id), enabled: canPreview, retry: false,
    staleTime: 0, refetchOnMount: "always",
  });
  // Held here, not in the form: the answer re-reads the plan, and a refused or changed plan would drop the form, and
  // its answer, while the run still reads as applied.
  const send = useRollback(run, onChanged);
  const answered = run.status === "APPLIED" && !run.rollback.pending_request ? send.data?.status : undefined;
  const pending = Boolean(answered) || run.status === "ROLLBACK_REQUESTED" || run.status === "ROLLBACK_RUNNING" || Boolean(run.rollback.pending_request);
  const closed = run.rollback.refusal_code === "import_rollback_window_closed" || (preview.error instanceof ApiError && preview.error.code === "import_rollback_window_closed");
  return <>
    <section className="card panel form" aria-labelledby="import-rollback">
      <h2 id="import-rollback" className="panel__title">{t("importRollback.title")}</h2>
      <p className="muted">{t("importRollback.kept")}</p>
      {run.status === "ROLLED_BACK" || pending ? <RollbackStatus status={answered ?? run.status} run={run} /> : <>
        {(closed || run.rollback.window_until) && <p>
          {closed && t("importRollback.closed")}
          {run.rollback.window_until && <> {t("importRollback.until", { until: fmtZonedDateTime(run.rollback.window_until), days: run.rollback.window_days })}</>}
        </p>}
        {closed ? <>
          <Link to="/people" search={{}}>{t("importRollback.openPeople")}</Link>
        </> : run.rollback.refusal_code ? <CommandError error={new ApiError(409, run.rollback.refusal_code, run.rollback.refusal_code)} own={importError} /> : canPreview ? <QueryState q={preview} own={importError}>
          {(plan) => <Execute key={plan.preview_digest} plan={plan} command={send} />}
        </QueryState> : preview.error ? <QueryState q={{ ...preview, data: undefined }} own={importError}>{() => null}</QueryState> : null}
      </>}
      {run.rollback.job?.error && <CommandError error={new ApiError(run.rollback.job.error.status, run.rollback.job.error.code, run.rollback.job.error.message)} own={importError} />}
    </section>
    {/* The inverse plan can span many rows. Mount the following review below its first settled read. */}
    {(!canPreview || !preview.isPending) && children}
  </>;
}

function Execute({ plan, command }: { plan: RollbackPreview; command: ReturnType<typeof useRollback> }) {
  const reasons = useQuery({ ...rollbackReasonsQuery, enabled: plan.mode !== "SETUP" });
  const [reason, setReason] = useState<Reason>({ code: null, memo: "" });
  const [acknowledged, setAcknowledged] = useState<string[]>([]);
  // The panel's command, sent with this form's plan and answers.
  const send = { ...command, mutate: (options?: Parameters<typeof command.mutate>[1]) => command.mutate({ plan, acknowledged: acknowledged.includes("acknowledged"), reason }, options) };
  if (send.error instanceof ApiError && send.error.status === 403) return <Denied error={send.error} />;
  const blocked = plan.blockers.length > 0;
  const reasonMissing = plan.mode !== "SETUP" && Boolean(reasonProblem(reason, OTHER));
  const disabled = blocked || !plan.allowed.includes("rollback") || !acknowledged.includes("acknowledged") || reasonMissing || send.isPending;
  return <>
    <h3>{t("importRollback.counts", { inserted: plan.rows.filter((r) => r.inserted).length, updated: plan.rows.filter((r) => !r.inserted).length })}</h3>
    {plan.rows.map((row) => <section key={row.employee_id} aria-label={row.employee_number ?? row.employee_id}>
      <h4><Link to="/people/$id" params={{ id: row.employee_id }} search={{}}>{row.employee_number ?? t("import.rows.unnumbered")}</Link></h4>
      <ul className={s.lines}>
        {row.inserted && <li>{t("importRollback.void")}</li>}
        {row.fields.map((field) => <li key={field.field}>{t("import.rows.change", { field: fieldLabel(field.field), before: value(field.current), after: field.field === "home_branch_id" ? t("importRollback.branchUnset") : value(field.before) })}</li>)}
        {row.effects.filter((effect) => effect !== "ledger" && effect !== "head_settled" && effect !== "home_branch_set").map((effect) => <li key={effect}>{t("importRollback.removeEffect", { effect: label("effect", effect) })}</li>)}
      </ul>
    </section>)}
    {blocked && <>
      <p role="alert">{t("importRollback.blocked")}</p>
      <Table label={t("importRollback.blockers")} rows={plan.blockers} rowId={(b) => [b.employee_id, b.kind, b.field, b.record, b.since].join(":")} columns={[
        { header: t("importRollback.person"), cell: (b) => <Link to="/people/$id" params={{ id: b.employee_id }} search={{}}>{b.employee_number ?? b.employee_id}</Link> },
        { header: t("importRollback.blocker"), cell: (b) => <>{label("blocker", b.kind)}{b.field && <> · {fieldLabel(b.field)}</>}{b.record && <> · {b.record}</>}</> },
        { header: t("importRollback.since"), cell: (b) => b.since ? fmtZonedDateTime(b.since) : t("import.rows.blank") },
      ]} />
    </>}
    {!blocked && <>
      {plan.mode !== "SETUP" && <QueryState q={reasons}>
        {(data) => <ReasonField label={t("importRollback.reason")} codes={data.items.filter((r) => r.active).map((r) => ({ code: r.code, label: reasonLabel(ROLLBACK_REASONS, r) }))} other={OTHER} value={reason} onChange={setReason} memoMax={NOTE_MAX} />}
      </QueryState>}
      <Checks label={t("importRollback.acknowledge")} items={[{ id: "acknowledged", label: t("importRollback.acknowledged") }]} value={acknowledged} onChange={setAcknowledged} isDisabled={send.isPending} />
    </>}
    <CommandError error={send.error} own={importError} />
    <div className={s.bar}><Button variant="primary" disabled={disabled} onClick={() => send.mutate(undefined)}>{t(plan.basis === "SECOND_PERSON" ? "importRollback.request" : plan.basis === "STEP_UP" ? "importRollback.stepUp" : "importRollback.execute")}</Button></div>
  </>;
}
