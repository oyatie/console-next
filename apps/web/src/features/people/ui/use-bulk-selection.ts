// The people a roster selection hands to the bulk workspace (spec E6): id → the name seen when picked, kept in
// memory between the roster and /people/bulk. memory only; a reload empties it and the page says how to
// pick again (a server-materialized selection, backend-followups EMP-UI, would make it a link).
import { useSyncExternalStore } from "react";
import type { AnyRouter } from "@tanstack/react-router";
import { NO_SELECTION, type Selection } from "../../../ui/long-table/selection";
import { signedInAccount } from "../api/bulk-receipt";
import type { GridKey } from "../domain/grid";
import type { PeopleSearch } from "../People";

let picked: ReadonlyMap<string, string> = new Map();
let column: GridKey | undefined;
/** The list a workspace was opened from: its address, the ticks handed over, whose they are, whether something was saved for them, and whether nobody has gone anywhere else since. */
let list: { href: string; search: PeopleSearch; handed: Selection; by: string | undefined; spent: boolean; open: boolean } | null = null;
const listeners = new Set<() => void>();
const viewOf = ({ pathname, search }: { pathname: string; search: PeopleSearch }) => `${pathname} ${search.tab ?? ""}`;

export const bulkSelection = {
  /** `field`: the one column to fill, when they were picked for what they are missing. */
  set: (m: ReadonlyMap<string, string>, field?: GridKey) => ((picked = new Map(m)), (column = field), bulkSelection.release(), listeners.forEach((l) => l())),
  column: () => column,
  people: () => picked,
  /** Hands the people ticked in the list on screen to a workspace, just before it is opened. */
  hand: (m: ReadonlyMap<string, string>, handed: Selection, router: Pick<AnyRouter, "state" | "subscribe">) => {
    bulkSelection.set(m);
    const { href, search } = router.state.location;
    const mine: NonNullable<typeof list> = (list = { href, search, handed, by: signedInAccount(), spent: false, open: true });
    let workspace: string | undefined;
    const off = router.subscribe("onBeforeNavigate", ({ toLocation: to }) => {
      if (list === mine && mine.open && (to.href === href || viewOf(to) === (workspace ??= viewOf(to)))) return;
      mine.open = false;
      off();
    });
  },
  /**
   * The ticks the list at `href` opens with, `kept` being those it remembers itself. Handed over, they come back only
   * straight from the workspace and to the same list, until something is saved for them: later the people may not be
   * what they were.
   */
  ticks: (href: string, kept: Selection): Selection => {
    if (list?.open && list.href === href && list.by === signedInAccount()) return list.spent ? NO_SELECTION : { kind: "ids", ids: new Set(picked.keys()) };
    return kept === list?.handed ? NO_SELECTION : kept;
  },
  /** Where Cancel leads: the list as it was left. */
  back: (): PeopleSearch => (list?.open ? list.search : {}),
  spend: () => void (list && (list.spent = true)),
  /** The list's ticks changed there: they are its own again. */
  release: () => void (list && (list.open = false)),
  drop: (id: string) => {
    const next = new Map(picked);
    next.delete(id);
    picked = next;
    listeners.forEach((l) => l());
  },
};

export const useBulkSelection = () =>
  useSyncExternalStore(
    (l) => (listeners.add(l), () => void listeners.delete(l)),
    () => picked,
  );
