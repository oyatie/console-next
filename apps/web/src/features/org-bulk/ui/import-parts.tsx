// SPDX-License-Identifier: LicenseRef-Proprietary
import { useMemo, useRef, useState } from "react";
import { useQueries, useQuery, type UseQueryResult } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import type { OrgStructureNodeServed as Node } from "@console/api/pending";
import { t } from "@console/i18n";
import { useCommand } from "../../../lib/react/command";
import { CommandError } from "../../../lib/react/command-error";
import { decodeSheetText, readDelimited, readXlsx, type Sheet } from "../../../lib/sheet-file";
import { entitiesRef as entitiesQuery } from "../../../reference/entity/api";
import { SiteNotes } from "../../../reference/org/ui/site-notes";
import { Button } from "../../../ui/button/button";
import { FileDrop } from "../../../ui/file-drop/file-drop";
import { Receipt } from "../../../ui/receipt/receipt";
import { BATCH_READS, commitBatches, headQueries, type Committed } from "../api";
import { columnsReady, guessColumns, headerRow, readRows, type ColumnMap } from "../domain/columns";
import { entityPrefix, importPlan, type Heads, type ImportPlan } from "../domain/import-plan";
import { deptWrites, emptyAnswers, entityOps, openQuestions, orgOps, ready, siteWrites, wpRef, type SiteAnswers } from "../domain/ops";
import { planCounts } from "../domain/plan";
import { entityValues, matchable, openPicks, rowEntity, withDefaults, workplaceValues, type Pick } from "../domain/values";
import { CommitError } from "./commit-error";
import { CommittedReceipt } from "./committed";
import { ImportColumns } from "./import-columns";
import { ImportPreview } from "./import-preview";
import { ImportValues } from "./import-values";
import s from "./bulk.module.css";

export const STEPS = ["file", "columns", "values", "preview", "apply"] as const;
type Step = (typeof STEPS)[number];
const FILES = [
  { mime: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", ext: "XLSX" },
  { mime: "text/csv", ext: "CSV" },
  { mime: "application/vnd.ms-excel", ext: "CSV" },
  { mime: "text/tab-separated-values", ext: "TSV" },
  { mime: "text/plain", ext: "TXT" },
] as const;
const MAX_BYTES = 10 * 1048576;

async function readFile(f: File): Promise<Sheet[]> {
  if (/\.xlsx$/i.test(f.name)) return (await readXlsx(await f.arrayBuffer())).filter((x) => x.rows.length > 0);
  return [{ name: f.name, rows: readDelimited(decodeSheetText(await f.arrayBuffer()).text) }];
}

/** The portions of a look-up as one: `people` only once every portion is read. */
const allHeads = (reads: UseQueryResult<{ items: components["schemas"]["Employee"][] }>[]) => ({
  failed: reads.filter((q) => q.isError),
  people: reads.every((q) => q.isSuccess) ? reads.flatMap((q) => q.data!.items) : undefined,
});

const totals = (plan: ImportPlan) =>
  plan.byEntity.map((b) => planCounts(b.rows)).reduce((a, c) => ({ sites: a.sites + c.workplaces, depts: a.depts + c.depts, links: a.links + c.links, changes: a.changes + c.changes }), { sites: 0, depts: 0, links: 0, changes: 0 });
/** What a commit recorded, by the plan that was sent. */
const doneText = (c: Committed, sent: ImportPlan) => {
  const { sites, depts, changes } = totals(sent);
  // A standing workplace none of whose values the server took was not changed.
  const missed = new Set(c.unwritten?.filter((w) => !c.sites?.some((x) => x.id === w.id) && !Object.values(c.workplaceIds).includes(w.id)).map((w) => w.id)).size;
  return sites + depts ? t("orgBulk.import.done", { sites, depts, changes: changes - missed }) : t("orgBulk.import.doneChanges", { count: changes - missed });
};

export function useImportWizard({ ents: allEntities, operating }: { ents: Node[]; operating: boolean }) {
  const [file, setFile] = useState<{ name: string; sheets: Sheet[] } | null>(null);
  const [unreadable, setUnreadable] = useState(false);
  const [sheet, setSheet] = useState(0);
  const [header, setHeader] = useState(0);
  const [cols, setCols] = useState<ColumnMap[]>([]);
  const [step, setStep] = useState<Step>("file");
  const [picks, setPicks] = useState<Record<string, Pick>>({});
  const [answers, setAnswers] = useState<Record<string, SiteAnswers>>({});
  const [done, setDone] = useState<{ c: Committed; message: string } | null>(null);
  /** The present heads and codes the person leaves, and whether rows whose head nobody is go without one. */
  const [kept, setKept] = useState<ReadonlySet<string>>(new Set());
  const [headless, setHeadless] = useState(false);
  const memo = useRef<{ entity?: Committed }>({});
  const records = useQuery(entitiesQuery);
  const ents = allEntities.filter((n) => records.data?.items.some((e) => e.id === n.id && matchable(e)));
  const corp = (id: string) => records.data?.items.find((e) => e.id === id)?.biz_kind === "CORPORATION";

  const grid = useMemo(() => file?.sheets[sheet]?.rows ?? [], [file, sheet]);
  const rows = useMemo(() => readRows(grid, header, cols), [grid, header, cols]);
  const eItems = useMemo(() => entityValues(rows, ents, records.data?.items), [rows, ents, records.data?.items]);
  // Each value's default answer stands until the person picks another; a legal entity's answer places its workplaces.
  const ePicks = useMemo(() => withDefaults(eItems, picks), [eItems, picks]);
  const wItems = useMemo(() => workplaceValues(rows, ents, (r) => rowEntity(r, ents, ePicks, eItems)), [rows, ents, ePicks, eItems]);
  const items = useMemo(() => [...eItems, ...wItems], [eItems, wItems]);
  const answered = useMemo(() => withDefaults(items, picks), [items, picks]);
  const numbers = useMemo(() => [...new Set(rows.map((r) => r.head).filter(Boolean))], [rows]);
  const lookup = useQueries({ queries: headQueries(numbers), combine: allHeads });
  const heads: Heads = useMemo(() => {
    const byNumber = new Map(lookup.people?.map((e) => [e.employee_number, e] as const));
    return new Map(lookup.people && numbers.map((n) => [n, byNumber.get(n) ?? null] as const));
  }, [lookup.people, numbers]);
  const plan = useMemo(() => {
    const given = headless ? rows.map((r) => (heads.get(r.head) === null ? { ...r, head: "" } : r)) : rows;
    return importPlan(given, ents, items, answered, heads, kept);
  }, [rows, ents, items, answered, heads, headless, kept]);
  const sum = totals(plan);
  const added = sum.sites + sum.depts;
  // The import applies during setup, where a new workplace's answers are optional: it goes with what was answered.
  const setup = !operating;
  const questions = plan.byEntity.reduce((n, b, i) => n + b.rows.filter((r) => r.level === "workplace" && r.status === "create").reduce((m, r) => m + openQuestions(answers[wpRef(r.at, entityPrefix(i))] ?? emptyAnswers(), setup), 0), 0);

  /** Which rows name a head nobody is depends on the columns: another choice of them asks again. */
  const mapColumns = (c: ColumnMap[]) => {
    setCols(c);
    setHeadless(false);
  };
  const pickSheet = (sheets: Sheet[], i: number) => {
    const g = sheets[i]!.rows;
    const h = headerRow(g);
    setSheet(i);
    setHeader(h);
    mapColumns(guessColumns(g[h] ?? []));
    setPicks({});
    setKept(new Set());
  };
  const load = async (f: File) => {
    try {
      const sheets = await readFile(f);
      if (!sheets.length) throw new Error("empty");
      setUnreadable(false);
      setFile({ name: f.name, sheets });
      pickSheet(sheets, 0);
      setStep("columns");
    } catch {
      setUnreadable(true);
    }
  };
  const commit = useCommand({
    run: (sent: ImportPlan, key: string) =>
      commitBatches(
        key,
        sent.byEntity.flatMap((b, i) => entityOps({ kind: "entity", node: b.entity }, b.rows, answers, corp(b.entity.id), entityPrefix(i), setup)),
        (ids) => sent.byEntity.flatMap((b, i) => orgOps({ kind: "entity", node: b.entity }, b.rows, ids, entityPrefix(i))),
        memo.current,
        (ids) => sent.byEntity.flatMap((b, i) => siteWrites(b.rows, ids, entityPrefix(i))),
      ),
    invalidates: BATCH_READS,
    announce: doneText,
    onSuccess: (c, sent) => {
      setDone({ c, message: doneText(c, sent) });
      setStep("apply");
    },
  });
  const restart = () => {
    setFile(null); setStep("file"); setPicks({}); setAnswers({}); setDone(null); memo.current = {};
  };

  const picksOpen = openPicks(items, answered);
  const canApply = !operating && records.isSuccess && plan.byEntity.every((b, i) => ready(b.rows, answers, entityPrefix(i), setup) || b.rows.every((r) => r.status === "link")) && lookup.people !== undefined && added + sum.changes > 0 && !commit.isPending;
  const used = cols.filter((c) => c.role !== "skip").length;
  const levels = cols.filter((c) => c.role === "path").length;
  const foot =
    step === "file" ? t("orgBulk.import.private")
    : step === "columns" ? (columnsReady(cols) ? t("orgBulk.import.columnsFoot", { total: cols.length, used, levels }) : t("orgBulk.import.columnsNeed"))
    : step === "values" ? (picksOpen ? t("orgBulk.import.valuesFoot", { count: picksOpen }) : t("orgBulk.import.valuesReady"))
    : operating ? t("orgBulk.operating")
    : questions ? t("orgBulk.import.previewFoot.questions", { count: questions })
    : !lookup.people ? t("orgBulk.import.previewFoot.heads", { count: numbers.length, failed: lookup.failed.length ? "yes" : "no" })
    : plan.errors.length ? t("orgBulk.import.previewFoot.errors", { count: plan.errors.length })
    : added ? t("orgBulk.import.previewFoot.ready", { sites: sum.sites, depts: sum.depts, links: sum.links + sum.changes, changes: sum.changes })
    : sum.changes ? t("orgBulk.import.previewFoot.changes", { count: sum.changes })
    : t("orgBulk.import.previewFoot.nothing");
  const blocked = (step === "columns" && !columnsReady(cols)) || (step === "values" && picksOpen > 0) || (step === "preview" && !canApply);
  const next = (to: Step) => () => !blocked && setStep(to);

  const fileLabel = file ? t("orgBulk.import.fileChip", { file: file.name, sheet: file.sheets[sheet]!.name, rows: rows.length }) : undefined;

  const stepBody = (
    <>
      {step === "file" && (
        <div className={s.body}>
          <FileDrop label={t("orgBulk.import.drop")} hint={t("orgBulk.import.dropHint")} accept={FILES} maxBytes={MAX_BYTES} onFiles={([f]) => f && void load(f)} error={unreadable ? t("orgBulk.import.unreadable") : undefined} />
        </div>
      )}
      {step === "columns" && file && (
        <ImportColumns sheets={file.sheets} sheet={sheet} onSheet={(i) => pickSheet(file.sheets, i)} header={header} onHeader={(h) => {
          setHeader(h);
          mapColumns(guessColumns(grid[h] ?? []));
        }} cols={cols} onCols={mapColumns} />
      )}
      {step === "values" && <ImportValues items={items} picks={answered} onPick={(k, p) => setPicks((x) => ({ ...x, [k]: p }))} ents={ents} rowCount={rows.length} />}
      {step === "preview" && <ImportPreview plan={plan} setup={setup} answers={answers} onAnswer={(ref, a) => setAnswers((x) => ({ ...x, [ref]: a }))} onKeep={(key, keep) => setKept((x) => (keep ? new Set([...x, key]) : new Set([...x].filter((k) => k !== key))))} onHeadless={() => setHeadless(true)} />}
      {step === "apply" && done && (
        <div className={s.body}>
          <CommittedReceipt committed={done.c} message={done.message} again={restart} againLabel={t("orgBulk.import.again")} />
          <SiteNotes writes={done.c.unwritten ?? []} say="orgBulk.import.unwritten" />
        </div>
      )}
    </>
  );

  const noticeView = (
    <>
      {commit.isPending && <Receipt state="sending" message={t("orgBulk.sending")} />}
      <CommitError
        error={commit.error}
        site={(ref) => commit.variables?.byEntity.flatMap((b, i) => b.rows.filter((r) => wpRef(r.at, entityPrefix(i)) === ref))[0]?.name}
        depts={(commit.variables?.byEntity ?? []).flatMap((b) => deptWrites(b.rows).map((r) => r.name))}
      />
      {step === "preview" && lookup.failed.length > 0 && (
        <CommandError read error={lookup.failed[0]!.error}>
          <Button onClick={() => lookup.failed.forEach((q) => void q.refetch())}>{t("orgBulk.import.headsRetry")}</Button>
        </CommandError>
      )}
    </>
  );

  const actionsView = step !== "apply" ? (
    <>
      {step !== "file" && <Button onClick={() => setStep(STEPS[STEPS.indexOf(step) - 1]!)}>{t("orgBulk.import.prev")}</Button>}
      {step === "columns" && <Button variant="primary" aria-disabled={blocked || undefined} aria-describedby="import-foot" onClick={next("values")}>{t("orgBulk.import.next.values")}</Button>}
      {step === "values" && <Button variant="primary" aria-disabled={blocked || undefined} aria-describedby="import-foot" onClick={next("preview")}>{t("orgBulk.import.next.preview")}</Button>}
      {step === "preview" && plan.errors.length > 0 && (
        <Button aria-disabled={blocked || undefined} aria-describedby="import-foot" onClick={() => !blocked && commit.mutate(plan)}>{t("orgBulk.import.applyExcluding", { count: plan.lines.apply })}</Button>
      )}
      {step === "preview" && (
        <Button variant="primary" aria-disabled={blocked || plan.errors.length > 0 || undefined} aria-describedby="import-foot" onClick={() => !blocked && !plan.errors.length && commit.mutate(plan)}>
          {t("orgBulk.import.apply", { count: added + sum.changes })}
        </Button>
      )}
    </>
  ) : null;

  return { step, fileLabel, foot, blocked, stepBody, noticeView, actionsView };
}
