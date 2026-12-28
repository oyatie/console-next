import { lazy, Suspense, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { components } from "@console/api/schema";
import { t } from "@console/i18n";
import { useQuery } from "@tanstack/react-query";
import { get } from "../../../lib/query";
import { Button } from "../../../ui/button/button";
import { NO_SELECTION, selectionCount, type Selection } from "../../../ui/long-table/selection";
import { CommandError } from "../../../lib/react/command-error";
import { LocalRefusal } from "../../../lib/refusal";
import { useNavigate, useRouter } from "@tanstack/react-router";
import { bulkSelection } from "./use-bulk-selection";
import { chunk } from "../../../lib/chunk-guard";
import { selectionQuery } from "../api/bulk-cancel";
import { useMatching } from "./use-roster";
import { selectionActs } from "../domain/bulk";
import { useSetupCancel } from "./use-setup-cancel";
import { useManagedLogins } from "../../../reference/authz/ui/use-managed-logins";
import { freshMatching } from "../api/matching";
import s from "./roster.module.css";

const BulkExitSheet = lazy(() => chunk(import("./bulk-exit-sheet")).then(m => ({ default: m.BulkExitSheet })));
const LoginsSheet = lazy(() => chunk(import("./logins-sheet")).then(m => ({ default: m.LoginsSheet })));
const BulkCancelSheet = lazy(() => chunk(import("./bulk-cancel-sheet")).then(m => ({ default: m.BulkCancelSheet })));

type Employee = components["schemas"]["Employee"];
/** What the selection bar opens: a bulk workspace, the logins sheet, the bulk exit sheet (CRUD), or, in setup, the bulk registration cancel dialog. */
type Act = "/people/bulk" | "/people/grid" | "/people/renew" | "logins" | "exit" | "cancel";
type Workspace = Exclude<Act, "exit" | "cancel">;
/** The people a job takes: the picked ids, or the roster's filter itself, bound to the count shown. */
type Picked = { employee_ids: string[] } | { selection: components["schemas"]["BulkJobSelection"] };

const UNSEEN_NAMES = 10;

/** The names of the people the list has shown, over every visit: a filter or a way through a record may have taken a picked one off it. */
const seen = new Map<string, string>();
const nameOf = (id: string) => seen.get(id) || bulkSelection.people().get(id) || "";

/** Every select-all open in this page, so a remounted selection bar never reuses an earlier open's read. */
let opens = 0;

/**
 * The selection bar's actions: open the bulk assignment workspace, or send the bulk exit (CRUD: one report each, as one
 * by one) or registration cancel to the server as one job, for any number of people, and drop picked people the current
 * list no longer shows. For a workspace a select-all-matching selection becomes ids (the whole filter, read page by
 * page, exclusions dropped); a job takes the filter itself.
 */
export function RosterBulk({ sel, rows, total, query, onClear, setup = false }: {
  sel: Selection;
  rows: Employee[];
  total?: number;
  query: object;
  onClear: (s: Selection) => void;
  /** In setup there is no exit or renewal to offer (domain/bulk selectionActs). */
  setup?: boolean;
}) {
  useEffect(() => rows.forEach((e) => seen.set(e.id, e.name)), [rows]);
  const [resolving, setResolving] = useState(false);
  // A resolved select-all opens a workspace once per open: navigating again on every render restarts the move to another
  // route, which then never lands.
  const went = useRef(false);
  const [mode, setMode] = useState<Workspace>("/people/bulk");
  // An exit or a registration cancel goes to the server as one job.
  const [job, setJob] = useState<{ act: "exit" | "cancel"; count: number; people: Picked; unseen?: string } | null>(null);
  const [opened, setOpened] = useState(0);
  const cancel = useSetupCancel();
  const logins = useManagedLogins() === "all";
  const [loginsFor, setLoginsFor] = useState<ReadonlyMap<string, string> | null>(null);
  const preview = useQuery({
    ...get("/api/v1/employees", { params: { query: { ...query, limit: 1, with_roster_stamp: true } } }),
    enabled: false, retry: false, gcTime: 0,
  });
  const [changed, setChanged] = useState<LocalRefusal | null>(null);
  const intent = useRef(0);
  const filters = JSON.stringify(selectionQuery(query));
  useLayoutEffect(() => {
    // Also invalidate when a pending read outlives the selection that requested it. A total that moves meanwhile is
    // the stamp read's to report: the count it answers no longer matches the one pressed.
    return () => { intent.current += 1; };
  }, [sel, filters]);
  const matching = useMatching(query, total, resolving && sel.kind === "all", opened);
  const excluded = sel.kind === "all" ? sel.excluded : null;
  const fresh = freshMatching(matching);
  const resolved = resolving && excluded && fresh ? new Map(fresh.items.filter((e) => !excluded.has(e.id)).map((e) => [e.id, e.name])) : null;
  // The resolved set counts too: people may have joined the filter since its total was read.
  const count = Math.max(selectionCount(sel, total ?? 0), resolved?.size ?? 0);
  const navigate = useNavigate(), router = useRouter();
  // The picked people go to the bulk workspace (spec E6-move); a select-all is resolved to ids first.
  const toWorkspace = (m: ReadonlyMap<string, string>, where: Workspace) => {
    if (where === "logins") return (setResolving(false), setLoginsFor(m));
    bulkSelection.hand(m, sel, router);
    void navigate(where === "/people/bulk" ? { to: "/people", search: previous => ({ ...previous, tab: "appointments" }) } : { to: where });
  };
  const shown = sel.kind === "ids" ? rows.filter((e) => sel.ids.has(e.id)).map((e) => e.id) : [];
  const hidden = sel.kind === "ids" ? sel.ids.size - shown.length : 0;
  const openDialog = async (act: Act = "/people/bulk") => {
    if (act === "cancel" || act === "exit") {
      if (preview.isFetching) return;
      setChanged(null);
      if (sel.kind === "ids") {
        // Who would be acted on without being on the screen: by name, the first ten.
        const named = [...sel.ids].filter((id) => !shown.includes(id)).flatMap((id) => nameOf(id) || []).slice(0, UNSEEN_NAMES);
        const unseen = hidden ? t("roster.selection.unseen", { names: named.join(", "), named: named.length, more: hidden - named.length }) : undefined;
        return setJob({ act, count, people: { employee_ids: [...sel.ids] }, unseen });
      }
      // Freeze the stamp with the dialog. A later live refresh must never change the pending command.
      const pending = ++intent.current;
      const result = await preview.refetch();
      if (intent.current !== pending) return;
      if (!result.isSuccess || result.isPlaceholderData) return;
      const stamp = result.data.roster_stamp;
      if (!stamp || result.data.total !== count + sel.excluded.size) return setChanged(new LocalRefusal(t("common.failed.code.bulk_selection_changed")));
      const selection = { query: selectionQuery(query), exclude_employee_ids: [...sel.excluded],
        expected_count: count, expected_roster_stamp: stamp };
      return setJob({ act, count, people: { selection } });
    }
    setMode(act);
    went.current = false;
    if (sel.kind === "all") {
      setOpened(++opens);
      return setResolving(true);
    }
    toWorkspace(new Map([...sel.ids].map((id) => [id, nameOf(id)])), act);
  };
  useEffect(() => {
    if (!resolved || went.current) return;
    went.current = true;
    toWorkspace(resolved, mode);
  });
  const started = () => (setJob(null), onClear(NO_SELECTION));
  return (
    <>
      {hidden > 0 && (
        <span className={s.inView}>
          {t("roster.selection.inView", { count: shown.length })}{" "}
          <Button variant="ghost" onClick={() => onClear({ kind: "ids", ids: new Set(shown) })}>{t("roster.selection.dropHidden", { count: hidden })}</Button>
        </span>
      )}
      {cancel && <Button id="crud-roster-bulk-cancel" aria-disabled={preview.isFetching || (resolving && !resolved) || undefined} onClick={() => openDialog("cancel")}>{t("crud.bulkCancel.open", { count })}</Button>}
      {selectionActs(setup).includes("exit") && <Button id="crud-roster-bulk-exit" aria-disabled={preview.isFetching || (resolving && !resolved) || undefined} onClick={() => openDialog("exit")}>{t("crud.bulkExit.open", { count })}</Button>}
      {selectionActs(setup).includes("/people/renew") && <Button aria-disabled={preview.isFetching || (resolving && !resolved) || undefined} onClick={() => openDialog("/people/renew")}>{t("renew.open", { count })}</Button>}
      {logins && <Button id="crud-roster-logins" aria-disabled={preview.isFetching || (resolving && !resolved) || undefined} onClick={() => openDialog("logins")}>{t("accounts.logins.open", { count })}</Button>}
      <Button aria-disabled={preview.isFetching || (resolving && !resolved) || undefined} onClick={() => openDialog("/people/grid")}>{t("bulkGrid.open", { count })}</Button>
      <Button variant="primary" aria-disabled={preview.isFetching || (resolving && !resolved) || undefined} onClick={() => openDialog()}>
        {/* Only for its own press, and kept until the move clears the bar: words that came back when the read landed would
            move everything after them. */}
        {resolving && mode === "/people/bulk" && !matching.isError ? t("roster.bulk.resolving") : t("people.bulk.open", { count })}
      </Button>
      {preview.isError && <CommandError error={preview.error} />}
      <CommandError error={changed} />
      {resolving && matching.isError && <CommandError error={matching.error} />}
      {loginsFor && <Suspense fallback={null}><LoginsSheet people={loginsFor} onClose={() => setLoginsFor(null)} /></Suspense>}
      {job?.act === "exit" && <Suspense fallback={null}><BulkExitSheet count={job.count} unseen={job.unseen} people={job.people} onClose={() => setJob(null)} onStarted={started} /></Suspense>}
      {job?.act === "cancel" && <Suspense fallback={null}><BulkCancelSheet count={job.count} unseen={job.unseen} body={job.people} onClose={() => setJob(null)} onStarted={started} /></Suspense>}
    </>
  );
}
