import { lazy, Suspense, useEffect, useRef, useState } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { NO_SELECTION, selectionCount, type Selection } from "../../../ui/long-table/selection";
import { CommandError } from "../../../lib/react/command-error";
import { useNavigate } from "@tanstack/react-router";
import { bulkSelection } from "./use-bulk-selection";
import { chunk } from "../../../lib/chunk-guard";
import type { BulkCancelRefusal } from "../api/bulk-cancel";
import { useMatching } from "./use-roster";
import { selectionActs } from "../domain/bulk";
import { useSetupCancel } from "./use-setup-cancel";
import { freshMatching } from "../api/matching";
import s from "./roster.module.css";

const BulkExitSheet = lazy(() => chunk(import("./bulk-exit-sheet")).then(m => ({ default: m.BulkExitSheet })));
const BulkCancelSheet = lazy(() => chunk(import("./bulk-cancel-sheet")).then(m => ({ default: m.BulkCancelSheet })));

type Employee = components["schemas"]["Employee"];
/** What the selection bar opens: a bulk workspace, the bulk exit sheet (CRUD), or, in setup, the bulk registration cancel dialog. */
type Act = "/people/bulk" | "/people/grid" | "/people/renew" | "exit" | "cancel";
const inSheet = (act: Act): act is "exit" | "cancel" => act === "exit" || act === "cancel";

/** Every select-all open in this page, so a remounted selection bar never reuses an earlier open's read. */
let opens = 0;

/**
 * The selection bar's actions: open the bulk assignment workspace or the bulk exit (CRUD: one report each, as one by
 * one) for the selected people, any number (each sends in requests of the server's cap), and drop picked people the
 * current list no longer shows. A select-all-matching selection becomes ids (the whole filter, read page by page,
 * exclusions dropped) when the dialog opens, so its count and names are seen before commit.
 */
export function RosterBulk({ sel, rows, total, query, onClear, onDone, setup = false }: {
  sel: Selection;
  rows: Employee[];
  total?: number;
  query: object;
  onClear: (s: Selection) => void;
  /** In setup there is no exit or renewal to offer (domain/bulk selectionActs). */
  setup?: boolean;
  /** The roster's receipt: the workspace records its batch itself; a registration cancel hands over who was refused. */
  onDone?: (message: string, batches?: { id: string; count: number }[], refused?: BulkCancelRefusal[]) => void;
}) {
  // Names of everyone picked, from every page seen: a picked row may leave the list when the filter changes.
  const names = useRef(new Map<string, string>());
  useEffect(() => rows.forEach((e) => names.current.set(e.id, e.name)), [rows]);
  const [resolving, setResolving] = useState(false);
  // A resolved select-all opens a workspace once per open: navigating again on every render restarts the move to another
  // route, which then never lands.
  const went = useRef(false);
  // The same picked set opens the bulk appointment workspace or the bulk exit sheet.
  const [mode, setMode] = useState<Act>("/people/bulk");
  const [sheet, setSheet] = useState<Map<string, string> | null>(null);
  const [opened, setOpened] = useState(0);
  const cancel = useSetupCancel();
  const matching = useMatching(query, total, resolving && sel.kind === "all", opened);
  const excluded = sel.kind === "all" ? sel.excluded : null;
  const fresh = freshMatching(matching);
  const resolved = resolving && excluded && fresh ? new Map(fresh.items.filter((e) => !excluded.has(e.id)).map((e) => [e.id, e.name])) : null;
  // The resolved set counts too: people may have joined the filter since its total was read.
  const count = Math.max(selectionCount(sel, total ?? 0), resolved?.size ?? 0);
  const navigate = useNavigate();
  // The picked people go to the bulk workspace (spec E6-move); a select-all is resolved to ids first.
  const toWorkspace = (m: ReadonlyMap<string, string>, where: Exclude<Act, "exit" | "cancel">) => {
    bulkSelection.set(m);
    // The workspace takes the picked people; the list does not keep them ticked for the way back.
    onClear(NO_SELECTION);
    void navigate(where === "/people/bulk" ? { to: "/people", search: previous => ({ ...previous, tab: "appointments" }) } : { to: where });
  };
  const open = (m: Map<string, string>, act: Act) => (inSheet(act) ? setSheet(m) : toWorkspace(m, act));
  const openDialog = (act: Act = "/people/bulk") => {
    setMode(act);
    went.current = false;
    if (sel.kind === "all") {
      setOpened(++opens);
      return setResolving(true);
    }
    open(new Map([...sel.ids].map((id) => [id, names.current.get(id) ?? ""])), act);
  };
  useEffect(() => {
    if (!resolved || inSheet(mode) || went.current) return;
    went.current = true;
    toWorkspace(resolved, mode);
  });
  // A resolved select-all opens its sheet on render, not from an effect, and keeps the people it opened with: a later
  // re-read of the filter (a focus, another tab's change) must not close the open sheet and drop what was typed in it.
  if (resolved && inSheet(mode) && !sheet) setSheet(resolved);
  const sheetFor = sheet;
  const closeSheet = () => (setSheet(null), setResolving(false), setMode("/people/bulk"));
  const shown = sel.kind === "ids" ? rows.filter((e) => sel.ids.has(e.id)).map((e) => e.id) : [];
  const hidden = sel.kind === "ids" ? sel.ids.size - shown.length : 0;
  return (
    <>
      {hidden > 0 && (
        <span className={s.inView}>
          {t("roster.selection.inView", { count: shown.length })}{" "}
          <Button variant="ghost" onClick={() => onClear({ kind: "ids", ids: new Set(shown) })}>{t("roster.selection.dropHidden", { count: hidden })}</Button>
        </span>
      )}
      {cancel && <Button id="crud-roster-bulk-cancel" aria-disabled={(resolving && !resolved) || undefined} onClick={() => openDialog("cancel")}>{t("crud.bulkCancel.open", { count })}</Button>}
      {selectionActs(setup).includes("exit") && <Button id="crud-roster-bulk-exit" aria-disabled={(resolving && !resolved) || undefined} onClick={() => openDialog("exit")}>{t("crud.bulkExit.open", { count })}</Button>}
      {selectionActs(setup).includes("/people/renew") && <Button aria-disabled={(resolving && !resolved) || undefined} onClick={() => openDialog("/people/renew")}>{t("renew.open", { count })}</Button>}
      <Button aria-disabled={(resolving && !resolved) || undefined} onClick={() => openDialog("/people/grid")}>{t("bulkGrid.open", { count })}</Button>
      <Button variant="primary" aria-disabled={(resolving && !resolved) || undefined} onClick={() => openDialog()}>
        {/* Only for its own press, and kept until the move clears the bar: words that came back when the read landed would
            move everything after them. */}
        {resolving && mode === "/people/bulk" && !matching.isError ? t("roster.bulk.resolving") : t("people.bulk.open", { count })}
      </Button>
      {resolving && matching.isError && <CommandError error={matching.error} />}
      {sheetFor && mode === "exit" && <Suspense fallback={null}><BulkExitSheet picked={sheetFor} onClose={closeSheet} /></Suspense>}
      {sheetFor && mode === "cancel" && <Suspense fallback={null}><BulkCancelSheet picked={sheetFor} onClose={closeSheet} onDone={(message, refused) => (closeSheet(), onDone?.(message, undefined, refused))} /></Suspense>}
    </>
  );
}
