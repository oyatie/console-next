// SPDX-License-Identifier: LicenseRef-Proprietary
import { useEffect, useRef, useState, type RefObject } from "react";
import { onUserInput } from "../../lib/react/announce";

/** Where the pointer was last seen on the page, or nothing once a key was pressed after it. */
export type LastPointer = RefObject<PointerEvent | undefined>;

const listen = (fn: (event: Event) => void) => {
  const stop = onUserInput(fn);
  document.addEventListener("pointermove", fn, true);
  return () => { stop(); document.removeEventListener("pointermove", fn, true); };
};

/** For a page that puts one card in the place of another: `useUnderPointer` of the next card reads it. */
export function useLastPointer(): LastPointer {
  const last = useRef<PointerEvent>(undefined);
  useEffect(() => listen(event => { last.current = event instanceof PointerEvent ? event : undefined; }), []);
  return last;
}

/**
 * Whether `box` came to stand under a pointer that has not left it since. A press there may be meant for what stood
 * in its place before, so the buttons in it wait, without a time limit, until the pointer moves off, a press lands
 * elsewhere (all a finger can do) or a key is pressed.
 */
export function useUnderPointer(box: RefObject<HTMLElement | null>, last: LastPointer | undefined) {
  const [under, setUnder] = useState(last !== undefined);
  useEffect(() => {
    if (!under) return;
    const inside = (event: Event | undefined) => {
      const at = box.current?.getBoundingClientRect();
      return at && event instanceof PointerEvent && event.clientX >= at.left && event.clientX <= at.right && event.clientY >= at.top && event.clientY <= at.bottom;
    };
    const look = (event: Event | undefined) => { if (!inside(event)) setUnder(false); };
    look(last?.current);
    return listen(look);
  }, [under, box, last]);
  return under;
}
