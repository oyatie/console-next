import { useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { downloadCsv } from "../../../lib/csv-download";
import { useCommand } from "../../../lib/react/command";
import { checklistRef } from "../../../reference/entity/api";
import { STRUCTURE_READS } from "../../../reference/org/api";
import { CommandError } from "../../../lib/react/command-error";
import { Button } from "../../../ui/button/button";
import { Card } from "../../../ui/card/card";
import { Chip } from "../../../ui/chip";
import { Checks } from "../../../ui/choice/checks";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { StatRow } from "../../../ui/key-value/key-value";
import { apply, changedRows, dryRun, importCode, lostAnswer, OTHER, readJob, retryAfterOf, SETUP_ENTRY } from "../api";
import type { ApplyJob, ImportDryRun, ImportPreview, ImportReport, ImportRow, ReviewItem } from "../domain/contract";
import { withoutDepartment } from "../domain/changes";
import { keepJob } from "../domain/job";

const BUSY_WAIT_MS = 15_000;
import { applyBlockers, deferredCount, reasonsMissing, tally, type Picks } from "../domain/steps";
import { rowOf } from "../domain/review";
import { firstActionableRowKey, hasMappedSexColumn, triageCounts, type TriageBucket } from "../domain/triage";
import { isValueItem, unitToCreate, valueItem } from "../domain/values";
import { importError, outcomeLabel } from "../present";
import { ChangedCells } from "./changed-cells";
import { DryRows } from "./dry-rows";
import { ExitCells } from "./exit-cells";
import { ReviewGroups } from "./review-groups";
import { ReviewQueue } from "./review-queue";
import { NewDepartments } from "./new-departments";
import { ValueTable } from "./value-table";
import { useExpiry } from "./use-expiry";
import s from "./import.module.css";

// Its side pane loads with it: no other step draws one.
export { ImportConsoleInspector } from "./import-console-inspector";

export type DryRunConsoleParts = {
  body: ReactNode;
  currentItem: ReviewItem | undefined;
  activeRow: ImportRow | undefined;
  sexMapped: boolean;
  resolveBusy: boolean;
  onResolve: (c: Picks) => void;
  onSheets: () => void;
  onDryRun: (d: ImportDryRun) => void;
  onExpired: () => void;
  consequence: ReactNode;
  changed: number;
  notice: ReactNode;
  actions: ReactNode;
};

/**
 * The dry run: the server's plan per row, its counted needs-review queue (each item answered in one click where the
 * server offers the choices, the dry run running again at once), and an apply bound to this dry run's digest (no
 * acknowledgement checkbox: the digest is the acknowledgement, B-14). Apply stays closed while an item blocks.
 */
export function DryRunStep({ picks, onPicks, dry, preview, signal, onDryRun, onApplied, onJob, onExpired, onSheets, onRestart, restartLabel = t("import.otherFile"), consoleShell }: {
  picks: Picks;
  onPicks: (c: Picks) => void;
  dry: ImportDryRun;
  preview?: ImportPreview;
  /** Ends the check when the user leaves this page. */
  signal?: AbortSignal;
  onDryRun: (d: ImportDryRun) => void;
  onApplied: (r: ImportReport) => void;
  /** The apply runs as a job (r3:hire-02): the page follows it. */
  onJob: (j: ApplyJob) => void;
  onExpired: () => void;
  onSheets: () => void;
  /** Back to the start, with the row the dry run is on (the sheet the rows were typed into opens on it). */
  onRestart: (row?: number) => void;
  /** What going back to the start says: another file, or the sheet the rows were typed into. */
  restartLabel?: string;
  consoleShell?: (parts: DryRunConsoleParts) => ReactNode;
}) {
  const [changed, setChanged] = useState(0);
  // One answer open at a time, in the value-link tables or the queue: the chosen one while it is still asked, else the first
  // blocking question (values first, as the page reads), so after each answer the next one is open.
  const [chosen, setChosen] = useState<string | null>(null);
  const [triage, setTriage] = useState<TriageBucket>("all");
  const [skipAck, setSkipAck] = useState<string[]>([]);
  const [selectedRowKey, setSelectedRowKey] = useState<string | null>(() => firstActionableRowKey(dry));
  // The dry run in which a person with nothing to answer was chosen: they stand alone until the next one, which goes on
  // with a question that it has about them, else with one that blocks; with neither they stay, to see their answer.
  const [alone, setAlone] = useState<ImportDryRun | null>(null);
  const asked = [...dry.review.items.filter(isValueItem), ...dry.review.items.filter((i) => !isValueItem(i))];
  const questionOf = (key: string | null) => {
    const row = dry.rows.find((r) => r.source_key === key);
    return row && asked.find((i) => i.sheet === row.sheet && i.row === row.row);
  };
  const theirs = alone ? questionOf(selectedRowKey)?.id : undefined;
  const sel = alone === dry ? null : theirs ?? (chosen && (asked.some((i) => i.id === chosen) || /^(remembered|auto):/.test(chosen)) ? chosen : null) ?? (asked.find((i) => i.blocking) ?? (alone ? undefined : asked[0]))?.id ?? null;
  const selectItem = (id: string) => {
    setAlone(null);
    setChosen(id);
    const match = asked.find((i) => i.id === id);
    const matchedRow = match ? rowOf(dry, match) : undefined;
    if (matchedRow) setSelectedRowKey(matchedRow.source_key);
  };
  const selectRow = (key: string) => {
    setSelectedRowKey(key);
    const question = questionOf(key);
    setChosen(question?.id ?? null);
    setAlone(question ? null : dry);
  };
  const block = applyBlockers(dry, picks);
  const skipUnresolved = block.canSkip && skipAck.includes("skip");
  const rerun = useCommand({ run: (c: Picks) => dryRun(dry.run_id, c, signal), onSuccess: (d: ImportDryRun) => (setSkipAck([]), onDryRun(d)) });
  /** An answer from the queue: kept on screen and sent with the next dry run straight away. */
  const resolve = (next: Picks) => (onPicks(next), setChanged(0), setSkipAck([]), rerun.mutate(next));
  const commit = useCommand({
    // Rows changed under the dry run (another writer): nothing was written, so it is computed again and the screen
    // says why; the new digest is what the next apply binds.
    run: async (): Promise<{ report: ImportReport } | { job: ApplyJob } | { changed: number }> => {
      try {
        return await apply(dry.run_id, dry.dry_run_digest, skipUnresolved);
      } catch (e) {
        // An answer that never came (r3:hire-02): the job may be running. Read the run before offering the apply again.
        if (lostAnswer(e)) {
          const job = await readJob(dry.run_id).catch(() => null);
          if (job && job.dry_run_digest === dry.dry_run_digest) return { job };
        }
        const rows = changedRows(e);
        if (rows === 0) throw e;
        onDryRun(await dryRun(dry.run_id, picks));
        return { changed: rows };
      }
    },
    // In setup the file also makes legal entities, workplaces and departments.
    invalidates: [...STRUCTURE_READS, "/api/v1/employment-assignments"],
    announce: (r) => ("report" in r ? t("import.done.announce", { inserted: r.report.inserted, updated: r.report.updated }) : "job" in r ? t("importJob.started") : t("import.changed", { count: r.changed })),
    onSuccess: (r) => ("report" in r ? onApplied(r.report) : "job" in r ? (keepJob({ runId: dry.run_id, digest: dry.dry_run_digest }), onJob(r.job)) : setChanged(r.changed)),
  });
  useExpiry(rerun.error ?? commit.error, onExpired);

  // A shed apply (503 import_apply_busy, Retry-After) holds the button that long: no second press while the server is full.
  const [hold, setHold] = useState(false);
  const press = () =>
    commit.mutate(undefined, {
      onError: (e) => void (importCode(e) === "import_apply_busy" && (setHold(true), setTimeout(() => setHold(false), retryAfterOf(e) ?? BUSY_WAIT_MS))),
    });
  const operating = useQuery({ ...checklistRef, retry: false }).data?.phase === "OPERATING";
  const missing = reasonsMissing(picks, OTHER, operating ? SETUP_ENTRY : undefined);
  const held = deferredCount(dry);
  const unsettledRows = dry.rows.filter((r) => !["insert", "update", "unchanged", "excluded"].includes(r.outcome));
  // A row without a name is never planned: it is no answer the apply waits for, only a row of the file it leaves out.
  const nameless = dry.nameless_rows ?? [];
  const leftOutRows = unsettledRows.length + nameless.length;
  const reason =
    hold ? t("import.block.busy")
    : block.pending ? t("import.block.pending")
    : block.rows > 0 && !skipUnresolved ? t("import.block.review", { count: block.rows })
    : null;
  const applyLabel = skipUnresolved
    ? t("import.apply.partial", { insert: dry.insert_candidates, update: dry.update_candidates, skipped: leftOutRows })
    : t("import.apply", { insert: dry.insert_candidates, update: dry.update_candidates });
  const rowsBy = tally(dry.rows);
  const stats: [string, number][] = [
    [outcomeLabel("insert"), dry.insert_candidates],
    [outcomeLabel("update"), dry.update_candidates],
    ...(rowsBy.held > 0 ? [[outcomeLabel("held"), rowsBy.held] as [string, number]] : []),
    [outcomeLabel("unchanged"), rowsBy.unchanged],
    [outcomeLabel("excluded"), dry.excluded_rows],
    [t("import.stat.review"), dry.review.count],
    [t("import.stat.blocking"), dry.review.blocking],
  ];

  const counts = triageCounts(dry.rows);
  const sexMapped = hasMappedSexColumn(preview);
  // A value question as the value table groups it (its answer covers every row with its key), remembered and catalog-matched
  // ones included; else a queue item.
  const currentItem = valueItem(dry, sel) ?? asked.find((i) => i.id === sel);
  // One person at a time: whoever the open question is about, else the chosen one. A question about a row the plan does
  // not hold (no name, a total) has no person: another one is not shown beside it.
  const activeRow =
    (currentItem ? rowOf(dry, currentItem) : dry.rows.find((r) => r.source_key === selectedRowKey))
    ?? (currentItem?.row == null ? dry.rows.find((r) => r.source_key === firstActionableRowKey(dry)) : undefined);

  const exitCells = <ExitCells dry={dry} picks={picks} busy={rerun.isPending} onDryRun={onDryRun} onExpired={onExpired} person={activeRow?.source_key} onPerson={selectRow} />;
  const noDepartment = withoutDepartment(dry.rows);
  const leaveUnstored = dry.leave_unstored_rows ?? 0;
  const consequenceBlock = (
    <>
      <p className={s.consequence}>{t("import.apply.consequence", { insert: dry.insert_candidates, update: dry.update_candidates, held })}</p>
      {(dry.setup_creates || dry.employment_type_empty_rows > 0 || dry.unplaced.rows > 0 || dry.phone_unstored_rows > 0) && (
        <div className={s.filters} role="group" aria-label={applyLabel}>
          {dry.setup_creates && <Chip tone="info">{t("import.apply.setupCreates", { entities: dry.setup_creates.legal_entities, workplaces: dry.setup_creates.workplaces, departments: dry.setup_creates.departments })}</Chip>}
          {dry.employment_type_empty_rows > 0 && <Chip tone="warn">{t("import.apply.emptyType", { count: dry.employment_type_empty_rows })}</Chip>}
          {dry.unplaced.rows > 0 && (
            <Chip tone="warn">
              {t("import.apply.unplaced", { count: dry.unplaced.rows })}
              {" · "}
              {Object.entries(dry.unplaced.by_reason).filter(([, n]) => n > 0).map(([k, n]) => `${t(`import.unplaced.${k as "no_place"}`)} ${n}`).join(" · ")}
            </Chip>
          )}
          {dry.phone_unstored_rows > 0 && <Chip tone="neutral">{t("import.apply.phoneUnstored", { count: dry.phone_unstored_rows })}</Chip>}
        </div>
      )}
      {leaveUnstored > 0 && <div className={s.filters}><Chip tone="neutral">{t("importReview.leaveUnstored", { count: leaveUnstored })}</Chip></div>}
      {noDepartment > 0 && <div className={s.filters}><Chip tone="neutral">{t("import.apply.noDepartment", { count: noDepartment })}</Chip></div>}
      {block.canSkip && (
        <Checks
          label={t("import.apply.skipUnresolvedLabel")}
          items={[{ id: "skip", label: t("import.apply.skipUnresolvedAck", { count: unsettledRows.length }) }]}
          value={skipAck}
          onChange={setSkipAck}
        />
      )}
    </>
  );
  const downloadUnresolved = () =>
    downloadCsv(
      "employee-import-unresolved.csv",
      ["sheet", "row", "source_key", "employee_number", "outcome", "reason"],
      [
        ...unsettledRows.map((r) => [
          r.sheet,
          r.row,
          r.source_key,
          r.employee_number ?? "",
          r.outcome,
          dry.review.items.find((i) => i.sheet === r.sheet && i.row === r.row)?.reason ?? r.exclusion_code ?? "",
        ]),
        ...nameless.map((r) => [r.sheet, r.row, r.source_key, r.employee_number ?? "", r.outcome, r.reason_code ?? ""]),
      ],
    );
  const noticeBlock = (
    <>
      {block.pending && <p className="muted" role="status">{t("import.rerun.pending")}</p>}
      <CommandError error={rerun.error ?? commit.error} own={importError} />
    </>
  );
  const actionButtons = (
    <>
      {/* An import that was asked for is not left behind unseen: its answer decides the next page. */}
      <Button disabled={commit.isSending} onClick={() => onRestart(activeRow?.row ?? currentItem?.row ?? undefined)}>{restartLabel}</Button>
      {missing > 0 ? (
        <DisabledReason control={(p) => <Button {...p}>{t("import.rerun")}</Button>} reason={t("import.block.reasons", { count: missing })} />
      ) : (
        <Button variant={block.pending ? "primary" : "secondary"} disabled={rerun.isPending} onClick={() => (setChanged(0), rerun.mutate(picks))}>{t("import.rerun")}</Button>
      )}
      {leftOutRows > 0 && (
        <Button onClick={downloadUnresolved}>{t("import.downloadUnresolvedCsv", { count: leftOutRows })}</Button>
      )}
      {reason ? (
        <DisabledReason control={(p) => <Button {...p} variant={block.pending ? "secondary" : "primary"}>{applyLabel}</Button>} reason={reason} />
      ) : (
        <Button variant="primary" disabled={commit.isPending || rerun.isPending} onClick={press}>{applyLabel}</Button>
      )}
    </>
  );

  if (consoleShell) {
    const summary = (
      <Card titleId="import-dry" title={t("import.dry.title")} meta={`${t("import.stat.review")} ${fmtNumber(counts.warn + counts.blocker)}`} flush look="flush">
        <StatRow
          label={t("import.triage.label")}
          items={[
            { key: "all", label: t("import.triage.all"), value: fmtNumber(counts.all), active: triage === "all", onPress: () => setTriage("all") },
            { key: "valid", label: t("import.triage.valid"), value: fmtNumber(counts.valid), active: triage === "valid", onPress: () => setTriage("valid") },
            { key: "warn", label: t("import.triage.warn"), value: fmtNumber(counts.warn), tone: "warn", active: triage === "warn", onPress: () => setTriage("warn") },
            // Before go-live a row nobody settled is left out and the rest apply: nothing blocks, so it never says so.
            { key: "blocker", label: t(counts.blocker > 0 && dry.review.blocking === 0 ? "import.triage.held" : "import.triage.blocker"), value: fmtNumber(counts.blocker), tone: "danger", active: triage === "blocker", onPress: () => setTriage("blocker") },
          ]}
        />
      </Card>
    );
    // The result card leads the body in the page's flow: the cards after it never slide under it as the page scrolls.
    const body = (
      <>
        {summary}
        <NewDepartments dry={dry} picks={picks} busy={rerun.isPending} onResolve={resolve} />
        {exitCells}
        <ValueTable dry={dry} picks={picks} busy={rerun.isPending} sel={sel} onSel={selectItem} onResolve={resolve} onSheets={onSheets} inlineResolve={false} consoleMode />
        <ReviewGroups dry={dry} picks={picks} busy={rerun.isPending} onResolve={resolve} />
        <ReviewQueue dry={dry} picks={picks} busy={rerun.isPending} sel={sel} onSel={selectItem} onResolve={resolve} onSheets={onSheets} inlineResolve={false} consoleMode />
        <ChangedCells dry={dry} consoleMode />
        <DryRows
          rows={dry.rows}
          consoleMode
          triage={triage}
          selectedKey={activeRow?.source_key ?? null}
          onSelectRow={selectRow}
          inlineDetail={false}
        />
      </>
    );
    return (
      <>
        {consoleShell({
          body,
          currentItem,
          activeRow,
          sexMapped,
          resolveBusy: rerun.isPending,
          onResolve: resolve,
          onSheets,
          onDryRun,
          onExpired,
          consequence: consequenceBlock,
          changed,
          notice: noticeBlock,
          actions: actionButtons,
        })}
      </>
    );
  }

  return (
    <>
      <section className="card panel" aria-labelledby="import-dry">
        <h2 id="import-dry" className="panel__title" tabIndex={-1}>{t("import.dry.title")}</h2>
        {changed > 0 && <div className="alert">{t("import.changed", { count: changed })}</div>}
        <div className="stats">
          {stats.map(([k, v]) => (
            <div key={k} className="stat"><span className="stat__label">{k}</span><span className="stat__value num">{fmtNumber(v)}</span></div>
          ))}
        </div>
      </section>
      <NewDepartments dry={dry} picks={picks} busy={rerun.isPending} onResolve={resolve} />
      {exitCells}
      <ValueTable dry={dry} picks={picks} busy={rerun.isPending} sel={sel} onSel={setChosen} onResolve={resolve} onSheets={onSheets} />
      <ReviewGroups dry={dry} picks={picks} busy={rerun.isPending} onResolve={resolve} />
      <ReviewQueue dry={dry} picks={picks} busy={rerun.isPending} sel={sel} onSel={setChosen} onResolve={resolve} onSheets={onSheets} />
      <ChangedCells dry={dry} />
      <DryRows rows={dry.rows} toCreate={(r) => unitToCreate(dry, r)} />
      <section className="card panel form" aria-label={applyLabel}>
        {consequenceBlock}
        {noticeBlock}
        <div className={s.bar}>{actionButtons}</div>
      </section>
    </>
  );
}
