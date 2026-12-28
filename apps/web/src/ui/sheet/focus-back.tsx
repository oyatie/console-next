// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";

const RETURN = "react-aria-focus-scope-restore";

/** What the modals that go in this commit were opened from. */
let going: (Element | null)[] = [];

/**
 * Drawn first inside a modal. React Aria gives the focus back in the frame after the modal has gone, and frees the page
 * behind it in an effect's cleanup, which can come later than that frame: the return then found its field inert, and the
 * focus was on nothing (https://github.com/adobe/react-spectrum/issues/10610). This makes the same return again once the
 * page is free.
 */
export function FocusBack() {
  const [opener] = useState(() => (typeof document === "undefined" ? null : document.activeElement));
  const back = useRef<Element>(null);
  const note = useCallback((event: Event) => { back.current ??= event.target as Element; }, []);
  useLayoutEffect(() => {
    // Left on where the page hid the modal while it waited and shows it again.
    document.removeEventListener(RETURN, note, true);
    // A receipt that takes the place of its form: the button it was opened from went with the form.
    if (!opener?.isConnected || opener === document.body) back.current ??= going.find((from) => from?.isConnected && from !== document.body) ?? null;
    // As the modal goes, not before: a list closing inside the open one returns its focus with the same event.
    // Caught on the way down: a sheet around this one stops the event on its way up.
    return () => {
      document.addEventListener(RETURN, note, true);
      going.push(back.current ?? opener);
      queueMicrotask(() => { going = []; });
    };
  }, [note, opener]);
  // The modal around this cleans up first, so the page is free here.
  useEffect(() => () => {
    document.removeEventListener(RETURN, note, true);
    if (!(back.current instanceof HTMLElement) || document.activeElement !== document.body) return;
    // A page that moves the focus itself (`focusSoon`) refuses the return, as it does React Aria's.
    if (back.current.dispatchEvent(new CustomEvent(RETURN, { bubbles: true, cancelable: true }))) back.current.focus({ preventScroll: true });
  }, [note]);
  return null;
}
