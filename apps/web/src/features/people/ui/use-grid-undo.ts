// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";

const STEPS = 50;

/** Undo and redo over what a grid holds and has not saved. `now` is one object for as long as nothing changes. */
export function useGridUndo<S extends object>(now: S, restore: (state: S) => void) {
  const [past, setPast] = useState<readonly S[]>([]), [future, setFuture] = useState<readonly S[]>([]);
  const last = past.at(-1), next = future[0];
  return {
    /** Before a change. The writes of one gesture start from one state, so they are one step. */
    remember: () => (setPast((all) => (all.at(-1) === now ? all : [...all.slice(1 - STEPS), now])), setFuture([])),
    undo: last && (() => (setPast(past.slice(0, -1)), setFuture([now, ...future]), restore(last))),
    redo: next && (() => (setPast([...past, now]), setFuture(future.slice(1)), restore(next))),
    /** After a save: what is saved is not taken back here. */
    forget: () => (setPast([]), setFuture([])),
  };
}
