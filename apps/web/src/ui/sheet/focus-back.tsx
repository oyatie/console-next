// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useEffect, useLayoutEffect, useRef } from "react";

const RETURN = "react-aria-focus-scope-restore";

/**
 * Drawn inside a sheet's modal. React Aria gives the focus back in the frame after the sheet has gone, and frees the page
 * behind it in an effect's cleanup, which can come later than that frame: the return then found its field inert, and the
 * focus was on nothing. This makes the same return again once the page is free.
 */
export function FocusBack() {
  const tried = useRef<Event>(null);
  const note = useCallback((event: Event) => { tried.current = event; }, []);
  // As the sheet goes, not before: a list closing inside the open sheet returns its focus with the same event.
  useLayoutEffect(() => () => document.addEventListener(RETURN, note), [note]);
  // The modal around this cleans up first, so the page is free here.
  useEffect(() => () => {
    document.removeEventListener(RETURN, note);
    const opener = tried.current?.target;
    if (opener instanceof HTMLElement && !tried.current?.defaultPrevented && document.activeElement === document.body) opener.focus({ preventScroll: true });
  }, [note]);
  return null;
}
