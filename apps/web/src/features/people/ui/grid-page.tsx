import { AccessGate } from "../../../reference/authz/ui/access-gate";
import { lazy, Suspense, useCallback, useMemo, useRef, useState, type MouseEvent } from "react";
import { flushSync } from "react-dom";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { Columns3, ClipboardPaste, Redo2, Undo2 } from "lucide-react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { chunk } from "../../../lib/chunk-guard";
import { label } from "../../../lib/labels";
import { announce } from "../../../lib/react/announce";
import { QueryState } from "../../../lib/react/query-state";
import { useCommand } from "../../../lib/react/command";
import { modHint } from "../../../lib/mod-hint";
import { checklistRef } from "../../../reference/entity/api";
import { Banner } from "../../../ui/banner/banner";
import { Button, IconButton, ToggleButton } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { EmptyState } from "../../../ui/empty-state";
import { Kbd } from "../../../ui/kbd/kbd";
import { SheetGrid, type SheetGridColumn, type SheetGridHandle } from "../../../ui/sheet-grid/sheet-grid";
import { ReadSkeleton } from "../../../ui/skeleton/skeleton";
import { commitBulkCorrection, previewBulkCorrection } from "../api/bulk-correction";
import { DETAIL_READS } from "../api/data-health";
import { LEAVE_BASES, WORK_ARRANGEMENTS } from "../domain/roster-facts";
import { DEFAULT_COLUMNS, GRID_FIELDS, TYPES, clears, isBlank, keepsOnPaste, parseTsv, previewCounts, readCell, refusedCells, rowState, shownText, shownValue, unsavedCells, type Cell, type GridKey } from "../domain/grid";
import { refusedText } from "../present";
import { GridColumns } from "./grid-columns";
import { GridDone } from "./grid-done";
import { GridPasteLines } from "./grid-paste-lines";
import { GridPreview } from "./grid-preview";
import { bulkSelection, useBulkSelection } from "./use-bulk-selection";
import { useGridData } from "./use-grid-data";
import { useGridPaste, type Edit, type WaitingLine } from "./use-grid-paste";
import { useGridUndo } from "./use-grid-undo";
import s from "./grid-page.module.css";
import { LocalRefusal } from "../../../lib/refusal";

const GridConsole = lazy(() => chunk(import("./grid-console")).then((m) => ({ default: m.GridConsole })));

type Preview = components["schemas"]["BulkEmployeeCorrectionPreview"];
type Result = components["schemas"]["BulkEmployeeCorrectionResult"];
type Filter = "all" | "changed" | "error" | "same";
type GridRow = { id: string; number: string | null; name: string; where?: string | null; current: readonly string[]; typed: readonly (string | undefined)[]; cells: readonly Cell[] };
const TYPE = { type: "employmentType", values: TYPES };

/**
 * Bulk edit (spec E6-grid, preview and done; MR-27): the picked people in a grid of the columns chosen, typed or pasted
 * into; the server then checks every row again and says what it will write (now, or after a second person), and one
 * commit bound to that check writes it. Dated changes for many people are not served: those columns are corrections.
 */
export function GridPage() {
  return <AccessGate domain="hr_basic" level="edit" tenant><GridWorkspace /></AccessGate>;
}

function GridWorkspace() {
  const nav = useNavigate();
  const picked = useBulkSelection();
  const [cols, setCols] = useState<GridKey[]>(() => {
    const only = bulkSelection.column();
    return only ? [only] : [...DEFAULT_COLUMNS];
  });
  const [pick, setPick] = useState(false);
  const closePick = useCallback(() => setPick(false), []);
  const [typed, setTyped] = useState<Record<string, Partial<Record<GridKey, string>>>>({});
  const [waiting, setWaiting] = useState<readonly WaitingLine[]>([]);
  const [notice, setNotice] = useState<string | null>(null);
  const [kept, setKept] = useState<string | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [activeCell, setActiveCell] = useState<{ row: string; col: string } | null>(null);
  const gridHandleRef = useRef<SheetGridHandle>(null);
  const [step, setStep] = useState<"edit" | "check" | "done">("edit");
  const [preview, setPreview] = useState<Preview | null>(null);
  /** The rows the check on screen was asked about. */
  const [asked, setAsked] = useState("");
  const [reason, setReason] = useState<string | null>(null);
  // In setup no reason is asked (owner): the server records its own.
  const setup = useQuery({ ...checklistRef, retry: false }).data?.phase === "SETUP";
  const [memo, setMemo] = useState("");
  const [tried, setTried] = useState(false);
  const [result, setResult] = useState<Result | null>(null);
  // Cells the server refused at the last check (BE-EMP-UI §6), marked once the user is back in the grid: errors until
  // typed again (marking them during the check would change what the commit re-checks).
  const [marks, setMarks] = useState<Record<string, Record<string, string>>>({});
  const fields = cols.map((k) => GRID_FIELDS.find((f) => f.key === k)!);
  const data = useGridData(picked, cols);
  const words = (k: GridKey): Record<string, string> =>
    k === "sex" ? { MALE: t("bulkGrid.sex.MALE"), FEMALE: t("bulkGrid.sex.FEMALE") } : k === "employment_type" ? Object.fromEntries(TYPES.map((v) => [v, label(TYPE, v)]))
    : k === "leave_settlement_basis" ? Object.fromEntries(LEAVE_BASES.map((v) => [v, t(`rosterFacts.leaveBasis.${v}`)]))
    : k === "work_arrangement" ? Object.fromEntries(WORK_ARRANGEMENTS.map((v) => [v, t(`attendancePatterns.kind.${v}`)])) : {};
  const fieldLabel = (key: string) => t(`bulkGrid.field.${key as GridKey}`);

  const rows: GridRow[] = data.people.map((e, i) => {
    const current = fields.map((f) => shownValue(f, data.value(i, f.key), words(f.key)));
    const tp = fields.map((f) => typed[e.id]?.[f.key]);
    return { id: e.id, number: e.employee_number ?? null, name: e.name, where: e.org_unit, current, typed: tp, cells: fields.map((f, c) => {
      const refused = marks[e.id]?.[f.key];
      if (refused) return { bad: "server" as const, code: refused };
      return tp[c] === undefined || tp[c] === current[c] ? { keep: true as const } : readCell(f, tp[c]!, words(f.key));
    }) };
  });
  const stateOf = (r: GridRow) => rowState(r.cells, r.current, r.typed.map((x, c) => x ?? r.current[c]!)), states = rows.map(stateOf);
  const sheetColumns: SheetGridColumn<GridRow>[] = fields.map((field, c) => ({
    key: field.key,
    header: fieldLabel(field.key),
    meta: t(`bulkGrid.tag.${field.cls}`),
    metaTone: field.cls === "second" ? "info" : "warn",
    // Coded columns take only their codes: Enter takes the first option typing narrows to.
    options: Object.values(words(field.key)), listed: true,
    cell: (row, r) => {
      const cell = row.cells[c]!;
      const value = row.typed[c] ?? row.current[c] ?? "";
      const changed = row.typed[c] !== undefined && "send" in cell && row.typed[c]!.trim() !== row.current[c];
      const invalid = "bad" in cell;
      return {
        label: t("bulkGrid.cell", { row: r + 1, field: fieldLabel(field.key) }), value, changed, keepOnPaste: keepsOnPaste(row.current[c] ?? ""),
        previous: row.current[c] || t("bulkGrid.blank"), invalid,
        error: invalid ? (cell.bad === "server" ? t("bulkGrid.err.server", { row: r + 1, field: fieldLabel(field.key), why: refusedText(cell.code) })
          : cell.bad !== "choice" ? t(`bulkGrid.err.${cell.bad}`, { row: r + 1, field: fieldLabel(field.key) })
          : t("bulkGrid.err.choice", { row: r + 1, field: fieldLabel(field.key), value })) : undefined,
        suggestion: invalid && cell.suggest ? { value: cell.suggest, content: t("bulkGrid.err.suggest", { value: cell.suggest }) } : undefined,
      };
    },
  }));
  const count = (k: Filter) => states.filter((x) => (k === "all" ? true : k === "error" ? x.errors > 0 : k === "changed" ? x.changed > 0 && !x.errors : !x.changed && !x.errors)).length;
  const shown = rows.filter((_, i) => filter === "all" || (filter === "error" ? states[i]!.errors > 0 : filter === "changed" ? states[i]!.changed > 0 && !states[i]!.errors : !states[i]!.changed && !states[i]!.errors));
  const firstCell = shown[0] ? { row: shown[0].id, col: cols[0]! } : null;
  const unmark = (ids: readonly string[]) => setMarks((all) => (ids.some((id) => all[id]) ? { ...all, ...Object.fromEntries(ids.map((id) => [id, {}])) } : all));
  /** Gives the keys to the grid: to the chosen cell, or to the first one where none was chosen yet. */
  const toGrid = () => {
    if (!activeCell) setActiveCell(firstCell);
    gridHandleRef.current?.focus();
  };
  const history = useGridUndo(useMemo(() => ({ typed, waiting, cols, notice }), [typed, waiting, cols, notice]), (was) => {
    setTyped(was.typed);
    setWaiting(was.waiting);
    setCols(was.cols);
    setNotice(was.notice);
    setKept(null);
    const back = rows.flatMap((row) => was.cols.flatMap((key) => (typed[row.id]?.[key] === was.typed[row.id]?.[key] ? [] : [{ row, key }]))), first = back[0];
    unmark(back.map(({ row }) => row.id));
    if (first) announce([first.row.name, fieldLabel(first.key), (was.typed[first.row.id]?.[first.key] ?? first.row.current[cols.indexOf(first.key)]) || t("bulkGrid.blank"), back.length > 1 && `+${back.length - 1}`].filter(Boolean).join(" · "));
    // As a spreadsheet does, go to what changed: it may be far from the rows on screen.
    if (filter === "all" && first) {
      setActiveCell({ row: first.row.id, col: first.key });
      gridHandleRef.current?.focus();
    }
    else if (waiting.length && !was.waiting.length) toGrid();
  });
  /** Pressed from the keyboard, the button keeps the focus: pressing it again undoes again, and opens no cell. */
  const fromButton = (run: () => void) => ({ detail, currentTarget }: MouseEvent<HTMLButtonElement>) => {
    flushSync(run);
    if (detail === 0) currentTarget.focus({ preventScroll: true });
  };
  const write = (edits: readonly Edit[]) => {
    unmark(edits.map(({ id }) => id));
    const recorded = new Map(rows.map((row) => [row.id, row.current]));
    const left = cols.filter((key, c) => !clears(key) && edits.some((edit) => edit.key === key && isBlank(edit.text) && recorded.get(edit.id)?.[c]));
    const said = left.length ? t("bulkGrid.kept", { columns: left.map(fieldLabel).join(", ") }) : null;
    setKept(said);
    if (said) announce(said);
    // Emptied, a cell is cleared; one that everyone must have goes back to what is recorded. What is recorded is no edit:
    // held as one, it would write over what a colleague records next.
    const news = edits.map(({ id, key, text }) => {
      const was = recorded.get(id)?.[cols.indexOf(key)] ?? "", next = !isBlank(text) ? text : clears(key) ? "" : was;
      return { id, key, text: next.trim() === was ? undefined : next };
    }).filter(({ id, key, text }) => text !== typed[id]?.[key]);
    if (!news.length) return;
    history.remember();
    setTyped((all) => {
      const next = { ...all };
      for (const { id, key, text } of news) next[id] = { ...next[id], [key]: text };
      return next;
    });
  };
  const titled = fields.map(({ key }) => ({ key, title: fieldLabel(key) }));
  const keepWaiting = (lines: readonly WaitingLine[]) => {
    history.remember();
    setWaiting(lines);
    // The sheet under the grid closes with its last row, and the keys it had go to the grid.
    if (waiting.length && !lines.length) toGrid();
  };
  const paste = useGridPaste({
    rows, shown, columns: titled, waiting, setWaiting: keepWaiting, setNotice, write, person: ({ id: key, number, name, where }) => ({ key, number, name, where }),
    cellAt: (row, i) => sheetColumns[i]!.cell(row, 0),
  });
  // Changes of someone the list no longer has are applied to nobody. They stay typed, for the person may come back.
  const listed = new Set(rows.map(({ id }) => id));
  const left = Object.entries(typed).flatMap(([id, cells]) => (!listed.has(id) && Object.values(cells).some((text) => text !== undefined) ? [picked.get(id) ?? ""] : []));
  const said = [kept ?? notice, left.length && t("bulkGrid.left", { n: left.length, name: left[0]! })].filter(Boolean).join(" · ");
  // The grid writes a fill or a cleared range one cell at a time: together they are one change, and one undo.
  const pending = useRef<Edit[]>([]);
  const onCell = (edit: Edit) => {
    if (pending.current.push(edit) > 1) return;
    queueMicrotask(() => write(pending.current.splice(0)));
  };
  const cellsBy = (cls: "now" | "second") => rows.reduce((n, r) => n + r.cells.filter((c, i) => "send" in c && fields[i]!.cls === cls && r.typed[i] !== r.current[i]).length, 0);
  const errors = states.reduce((n, x) => n + x.errors, 0), emptied = states.reduce((n, x) => n + x.emptied, 0);
  const firstError = () => {
    const wrong = (row: GridRow) => row.cells.some((cell) => "bad" in cell), row = shown.find(wrong) ?? rows.find(wrong);
    if (!row) return;
    if (!shown.includes(row)) setFilter("all");
    setActiveCell({ row: row.id, col: cols[row.cells.findIndex((cell) => "bad" in cell)]! });
    gridHandleRef.current?.focus();
  };

  const body = () => ({
    rows: rows.flatMap((r, i) => {
      const changes = Object.fromEntries(r.cells.flatMap((c, ci) => ("send" in c && r.typed[ci] !== r.current[ci] ? [[fields[ci]!.key, c.send]] : [])));
      return Object.keys(changes).length ? [{ employee_id: r.id, changes, expected_updated_at: data.updatedAt(i) }] : [];
    }),
    // The check runs before a reason is picked (it shows what would be written); the commit re-checks with it.
    reason_code: reason ?? (setup ? undefined : "PREVIEW"),
    note: memo.trim() || undefined,
  });
  const ask = async () => {
    const now = body();
    return { body: now, rows: JSON.stringify(now.rows), preview: await previewBulkCorrection(now) };
  };
  const show = (now: { rows: string; preview: Preview }) => (setPreview(now.preview), setAsked(now.rows));
  const check = useCommand({ run: ask, onSuccess: (now) => (show(now), setStep("check")) });
  // The digest binds the reason and memo too: the commit checks again with them, and writes only when it is asked about the
  // same rows and says the same of each as the one on screen (otherwise the new one is shown and nothing is written).
  const commit = useCommand({
    run: async (_: void, key: string) => {
      const now = await ask();
      if (now.rows !== asked || JSON.stringify(now.preview.rows) !== JSON.stringify(preview!.rows)) {
        show(now);
        throw new LocalRefusal(t("bulkGrid.changedMeanwhile"));
      }
      return commitBulkCorrection(now.body, now.preview, key);
    },
    invalidates: DETAIL_READS,
    // What is saved is taken back from its history, never by undoing what was typed.
    onSuccess: (r) => (history.forget(), bulkSelection.spend(), setResult(r), setStep("done")),
  });
  // After applying, the grid keeps only what was not written: cells in error or refused, cells held for a passkey, and
  // every cell of a refused row. It is still the same correction, so its reason and memo stay.
  const fixLeft = () => {
    const unsaved = result ? unsavedCells(result) : () => false;
    const marked = preview ? refusedCells(preview) : {};
    setTyped(Object.fromEntries(rows.map((r) => [r.id, Object.fromEntries(r.cells.flatMap((c, i) => (r.typed[i] !== undefined && ("bad" in c || marked[r.id]?.[fields[i]!.key] || unsaved(r.id, fields[i]!.key)) ? [[fields[i]!.key, r.typed[i]]] : [])))])));
    setMarks(marked);
    setPreview(null);
    setResult(null);
    setTried(false);
    setStep("edit");
  };

  // The scope reads as the one unit everyone is in, else "the picked people".
  const units = new Set(data.people.map((e) => e.org_unit ?? ""));
  const scope = units.size === 1 && [...units][0] ? [...units][0]! : t("bulkGrid.scopeAll");
  if (data.q.data === undefined) return <div className="page"><QueryState q={data.q} layout="grid">{() => null}</QueryState></div>;
  if (picked.size === 0)
    return <QueryState q={data.q} layout="grid">{() => <div className="page"><EmptyState title={t("bulk.page.empty.title")} reason={t("bulkGrid.empty.reason")} actions={<Link className={buttonClass("primary")} to="/people" search={{}}>{t("bulk.page.empty.action")}</Link>} /></div>}</QueryState>;
  const c = preview ? previewCounts(preview) : null;
  const steps = [
    { key: "people", label: t("bulkGrid.step.people"), state: "done" as const },
    { key: "edit", label: t("bulkGrid.step.edit"), state: step === "edit" ? ("current" as const) : ("done" as const) },
    { key: "check", label: t("bulkGrid.step.check"), state: step === "check" ? ("current" as const) : step === "done" ? ("done" as const) : ("waiting" as const) },
    { key: "apply", label: t("bulkGrid.step.apply"), state: step === "done" ? ("current" as const) : ("waiting" as const) },
  ];
  const stepBody = (
    <>
      {step === "edit" && (
        <>
          <div className={s.toolbar}>
            {pick && <GridColumns value={cols} onChange={(next) => (history.remember(), setCols(next))} onClose={closePick} />}
            <span className={s.source}>{t("bulkGrid.source", { n: rows.length })}</span>
            <div role="group" aria-label={t("bulkGrid.filter")} className={s.filters}>
              {(["all", "changed", "error", "same"] as const).map((k) => <ToggleButton key={k} pressed={filter === k} onClick={() => setFilter(k)}>{t(`bulkGrid.filter.${k}`, { n: count(k) })}</ToggleButton>)}
            </div>
            <bdi className={s.verbChip}>{t("bulkGrid.verb.correct")}</bdi>
            <span className={s.grow} />
            <IconButton variant="secondary" label={`${t("bulkGrid.undo")} (${modHint("Z")})`} aria-disabled={!history.undo || undefined} onClick={history.undo && fromButton(history.undo)}><Undo2 size={16} aria-hidden /></IconButton>
            <IconButton variant="secondary" label={`${t("bulkGrid.redo")} (${modHint("Y")})`} aria-disabled={!history.redo || undefined} onClick={history.redo && fromButton(history.redo)}><Redo2 size={16} aria-hidden /></IconButton>
            <Button aria-expanded={pick} onClick={() => setPick((x) => !x)}><Columns3 size={16} aria-hidden />{t("bulkGrid.columns", { n: cols.length })}</Button>
            <Button onClick={toGrid}><ClipboardPaste size={16} aria-hidden />{t("bulkGrid.paste")}<Kbd keys={modHint("V")} /></Button>
            <Button onClick={(e) => fromButton(() => gridHandleRef.current?.fillDown())(e)}>{t("bulkGrid.fill")}<Kbd keys="Ctrl+D" /></Button>
          </div>
          {said && <Banner tone="warn" placement="page" title={said} />}
          {/* oxlint-disable-next-line jsx-a11y/no-noninteractive-tabindex -- Scrollable SheetGrid host needs keyboard access. */}
          <div className={s.gridWrapFlush} tabIndex={0} role="region" aria-label={t("bulkGrid.title", { scope: t("bulkGrid.scopeAll") })}>
            <SheetGrid handleRef={gridHandleRef} rows={shown} rowKey={(row) => row.id} columns={sheetColumns}
              leading={[{ key: "number", header: t("bulkGrid.col.number"), cell: (row) => row.number ?? "—", className: "num" }, { key: "name", header: t("bulkGrid.col.name"), cell: (row) => row.name }]}
              tail={{ header: t("bulkGrid.col.status"), cell: (row) => {
                const state = stateOf(row);
                return state.errors ? { tone: "error", content: t("bulkGrid.status.error") } : state.changed ? { tone: "changed", content: t("bulkGrid.status.changed", { n: state.changed }) } : { tone: "same", content: t("bulkGrid.status.same") };
              } }} rowHeader={t("bulkGrid.col.row")} activeCell={activeCell} onActiveChange={setActiveCell}
              label={t("bulkGrid.title", { scope: t("bulkGrid.scopeAll") })} parsePaste={parseTsv} onPaste={paste.paste}
              onCell={(row, column, text) => onCell({ id: row.id, key: column as GridKey, text })} />
          </div>
          {paste.waiting.length > 0 && <GridPasteLines paste={paste} columns={titled} />}
        </>
      )}
      {step === "done" && result && c && <GridDone result={result} cells={c.cells} now={c.now} reason={reason ? t(`bulkGrid.reason.${reason}` as never) : ""} left={errors} held={paste.waiting.length} refusedCells={preview ? Object.values(refusedCells(preview)).reduce((n, m) => n + Object.keys(m).length, 0) : 0} onFix={fixLeft} />}
      {step === "check" && preview && <GridPreview preview={preview} columns={fields} label={fieldLabel} show={(key, raw) => { const f = GRID_FIELDS.find((x) => x.key === key); return f ? shownText(f, raw, words(f.key)) : (raw ?? ""); }} who={(id) => rows.find((r) => r.id === id)} reason={reason} onReason={setReason} memo={memo} onMemo={setMemo} tried={tried} setup={setup} />}
    </>
  );

  return (
    <Suspense fallback={<ReadSkeleton layout="grid" />}>
      <GridConsole
        q={data.q}
        scope={scope}
        steps={steps}
        step={step}
        body={stepBody}
        errors={errors}
        emptied={step === "check" && c ? c.emptied : emptied}
        held={paste.waiting.length}
        changedPeople={rows.filter((_, i) => states[i]!.changed > 0).length}
        nowCells={cellsBy("now")}
        secondCells={cellsBy("second")}
        previewCounts={c}
        checkPending={check.isPending}
        commitPending={commit.isPending}
        hasRowsToCheck={body().rows.length > 0}
        error={check.error ?? commit.error}
        onFirstError={firstError}
        onUndo={history.undo}
        onRedo={history.redo}
        onCheck={() => check.mutate()}
        onBack={() => (preview && setMarks(refusedCells(preview)), setStep("edit"))}
        onCommit={() => (setTried(true), (reason || setup) && commit.mutate())}
        onClose={() => void nav({ to: "/people", search: bulkSelection.back() })}
      />
    </Suspense>
  );
}
