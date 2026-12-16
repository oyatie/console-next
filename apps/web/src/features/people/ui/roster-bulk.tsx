import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { Button } from "../../../ui/button/button";
import { DisabledReason } from "../../../ui/disabled-reason/disabled-reason";
import { selectionCount, type Selection } from "../../../ui/long-table/selection";
import { CommandError } from "../../../lib/react/command-error";
import { useNavigate } from "@tanstack/react-router";
import { bulkSelection } from "./use-bulk-selection";
import { chunk } from "../../../lib/chunk-guard";
import { checklistRef } from "../../../reference/entity/api";
import { myAccessQuery } from "../../../reference/authz/api";
import { accessRefusal } from "../../../reference/authz/domain/access";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import type { BulkCancelRefusal } from "../api/bulk-cancel";
import { BULK_MAX, useMatching } from "./use-roster";
import s from "./roster.module.css";

const BulkExitSheet = lazy(() => chunk(import("./bulk-exit-sheet")).then(m => ({ default: m.BulkExitSheet })));
const BulkCancelSheet = lazy(() => chunk(import("./bulk-cancel-sheet")).then(m => ({ default: m.BulkCancelSheet })));

type Employee = components["schemas"]["Employee"];
/** What the selection bar opens: a bulk workspace, the bulk exit sheet (CRUD), or, in setup, the bulk registration cancel dialog. */
type Act = "/people/bulk" | "/people/grid" | "/people/renew" | "exit" | "cancel";
const inSheet = (act: Act): act is "exit" | "cancel" => act === "exit" || act === "cancel";

/**
 * The selection bar's actions: open the bulk assignment workspace or the bulk exit (CRUD: one report each, as one by
 * one) for the selected people (never more than one command takes), and drop picked people the current list no longer shows. A select-all-matching selection becomes ids
 * (one read of the filter, exclusions dropped) when the dialog opens, so its count and names are seen before commit.
 */
export function RosterBulk({ sel, rows, total, query, onClear, onDone }: {
  sel: Selection;
  rows: Employee[];
  total?: number;
  query: object;
  onClear: (s: Selection) => void;
  /** The roster's receipt: the workspace records its batch itself; a registration cancel hands over who was refused. */
  onDone?: (message: string, batch?: { id: string; count: number }, refused?: BulkCancelRefusal[]) => void;
}) {
  // Names of everyone picked, from every page seen: a picked row may leave the list when the filter changes.
  const names = useRef(new Map<string, string>());
  useEffect(() => rows.forEach((e) => names.current.set(e.id, e.name)), [rows]);
  const [resolving, setResolving] = useState(false);
  // The same picked set opens the bulk appointment workspace or the bulk exit sheet.
  const [mode, setMode] = useState<Act>("/people/bulk");
  const [sheet, setSheet] = useState<Map<string, string> | null>(null);
  // Registration cancel exists only before go-live; the server refuses it after (phase_not_setup).
  const setup = useQuery({ ...checklistRef, retry: false }).data?.phase === "SETUP";
  // The server lets only an org-wide employee manager send it; the roster has already read this access.
  const access = useQuery({ ...myAccessQuery, refetchOnMount: false }).data;
  const cancel = setup && !!access && accessRefusal(access, operationAccess["POST /api/v1/employees/setup-deletes"]) === null;
  const matching = useMatching(query, total, resolving && sel.kind === "all");
  const excluded = sel.kind === "all" ? sel.excluded : null;
  const resolved = resolving && excluded && matching.data ? new Map(matching.data.items.filter((e) => !excluded.has(e.id)).map((e) => [e.id, e.name])) : null;
  // The resolved set counts too: people may have joined the filter since its total was read.
  const count = Math.max(selectionCount(sel, total ?? 0), resolved?.size ?? 0);
  const tooMany = count > BULK_MAX;
  const navigate = useNavigate();
  // The picked people go to the bulk workspace (spec E6-move); a select-all is resolved to ids first.
  const toWorkspace = (m: ReadonlyMap<string, string>, where: Exclude<Act, "exit" | "cancel">) => {
    bulkSelection.set(m);
    void navigate(where === "/people/bulk" ? { to: "/people", search: previous => ({ ...previous, tab: "appointments" }) } : { to: where });
  };
  const open = (m: Map<string, string>, act: Act) => (inSheet(act) ? setSheet(m) : toWorkspace(m, act));
  const openDialog = (act: Act = "/people/bulk") => {
    setMode(act);
    if (sel.kind === "all") return setResolving(true);
    open(new Map([...sel.ids].map((id) => [id, names.current.get(id) ?? ""])), act);
  };
  useEffect(() => {
    if (resolved && !tooMany && !inSheet(mode)) toWorkspace(resolved, mode);
  });
  // A resolved select-all opens its sheet on render, not from an effect.
  const sheetFor = sheet ?? (inSheet(mode) && !tooMany ? resolved : null);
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
      {tooMany ? (
        <DisabledReason layout="inline" reason={t("roster.bulk.tooMany", { max: BULK_MAX })} control={(d) => <Button variant="primary" {...d}>{t("people.bulk.open", { count })}</Button>} />
      ) : (
        <>
          {cancel && <Button id="crud-roster-bulk-cancel" aria-disabled={(resolving && !resolved) || undefined} onClick={() => openDialog("cancel")}>{t("crud.bulkCancel.open", { count })}</Button>}
          <Button id="crud-roster-bulk-exit" aria-disabled={(resolving && !resolved) || undefined} onClick={() => openDialog("exit")}>{t("crud.bulkExit.open", { count })}</Button>
          <Button aria-disabled={(resolving && !resolved) || undefined} onClick={() => openDialog("/people/renew")}>{t("renew.open", { count })}</Button>
          <Button aria-disabled={(resolving && !resolved) || undefined} onClick={() => openDialog("/people/grid")}>{t("bulkGrid.open", { count })}</Button>
        </>
      )}
      {!tooMany && (
        <Button variant="primary" aria-disabled={(resolving && !resolved) || undefined} onClick={() => openDialog()}>
          {resolving && !resolved && !matching.isError ? t("roster.bulk.resolving") : t("people.bulk.open", { count })}
        </Button>
      )}
      {resolving && matching.isError && <CommandError error={matching.error} />}
      {sheetFor && mode === "exit" && <Suspense fallback={null}><BulkExitSheet picked={sheetFor} onClose={closeSheet} /></Suspense>}
      {sheetFor && mode === "cancel" && <Suspense fallback={null}><BulkCancelSheet picked={sheetFor} onClose={closeSheet} onDone={(message, refused) => (closeSheet(), onDone?.(message, undefined, refused))} /></Suspense>}
    </>
  );
}
