// SPDX-License-Identifier: LicenseRef-Proprietary
import { useLayoutEffect, useRef, useState, type MouseEvent, type PointerEvent, type RefObject } from "react";

/**
 * Reaching a figure marks it whole, so what is typed replaces it instead of joining it; a second click sets the caret.
 * Never by touch, where a selection opens the phone's menu over the field.
 */
export function useArrival(input: RefObject<HTMLInputElement | null>) {
  const [focused, setFocused] = useState(false);
  const visit = useRef<"key" | "mouse" | "on">("key");
  // A box that shows other text while it is typed in drops the browser's own selection on focus: it is made again after that.
  useLayoutEffect(() => {
    const box = input.current;
    if (!focused || !box) return;
    if (visit.current === "key" && !matchMedia("(pointer: coarse)").matches) box.select();
    // A field left for another window stays the active element: back here the amount is typed on, not over.
    return () => { visit.current = document.activeElement === box ? "on" : "key"; };
  }, [focused, input]);
  const arrival = {
    onPointerDown: (event: PointerEvent) => { visit.current = !focused && event.pointerType === "mouse" ? "mouse" : "on"; },
    // A finger that scrolls away from the field never reached it.
    onPointerCancel: () => { if (!focused) visit.current = "key"; },
    onClick: ({ currentTarget: box }: MouseEvent<HTMLInputElement>) => {
      if (visit.current === "mouse" && box.selectionStart === box.selectionEnd) box.select();
    },
    onFocus: () => setFocused(true),
    onBlur: () => setFocused(false),
  };
  return { focused, arrival };
}
