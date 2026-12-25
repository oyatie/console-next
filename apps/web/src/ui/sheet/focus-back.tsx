// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

const RETURN = "react-aria-focus-scope-restore";

/** What the modal that is going was opened from, until the page behind it is free. */
let going: Element | null = null;

/**
 * Drawn first inside a modal. React Aria gives the focus back in the frame after the modal has gone, and frees the page
 * behind it in an effect's cleanup, which can come later than that frame: the return then found its field inert, and the
 * focus was on nothing (https://github.com/adobe/react-spectrum/issues/10610). This makes the same return again once the
 * page is free.
 */
export function FocusBack() {
  const [opener] = useState(() => (typeof document === "undefined" ? null : document.activeElement));
  const former = useRef<Element>(null);
  const tried = useRef<Event>(null);
  const note = useCallback((event: Event) => { tried.current = event; }, []);
  useLayoutEffect(() => {
    // A receipt that takes the place of its form: the button it was opened from went with the form.
    if (!opener?.isConnected || opener === document.body) former.current = going;
    // As the modal goes, not before: a list closing inside the open one returns its focus with the same event.
    // Caught on the way down: a sheet around this one stops the event on its way up.
    return () => {
      document.addEventListener(RETURN, note, true);
      going = former.current ?? opener;
    };
  }, [note, opener]);
  // The modal around this cleans up first, so the page is free here.
  useEffect(() => () => {
    document.removeEventListener(RETURN, note, true);
    going = null;
    const back = former.current ?? (tried.current?.defaultPrevented ? null : tried.current?.target);
    if (back instanceof HTMLElement && document.activeElement === document.body) back.focus({ preventScroll: true });
  }, [note]);
  return null;
}
