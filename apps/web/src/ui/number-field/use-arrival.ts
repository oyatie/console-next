// SPDX-License-Identifier: LicenseRef-Proprietary
import { useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent, type RefObject } from "react";

/**
 * A figure that is reached is marked whole, whatever led there, and stays marked until somebody types, moves the caret or
 * sets it with a second click: what is typed or pasted replaces it instead of joining it.
 * Never by touch, where a selection opens the phone's menu over the field.
 */
export function useArrival(input: RefObject<HTMLInputElement | null>) {
  const [focused, setFocused] = useState(false);
  const marked = useRef(false);
  /** What the press under way is: by touch, the one that reached the box, or a later one. */
  const press = useRef<"touch" | "first" | "later">("later");
  const windowLeft = useRef(false);
  // At each drawing: text written by the program drops the browser's selection. Never into a press, which would drag the marked text.
  useLayoutEffect(() => {
    const box = input.current;
    if (box && marked.current && press.current !== "first" && !matchMedia("(pointer: coarse)").matches) box.select();
  });
  const arrival = {
    onPointerDown: (event: PointerEvent<HTMLInputElement>) => {
      const first = !focused || (windowLeft.current && marked.current);
      press.current = event.pointerType !== "mouse" ? "touch" : first ? "first" : "later";
      windowLeft.current = false;
      // A browser sets the caret inside marked text only after the click: unmarked, this press is like the first one.
      if (press.current === "first" && focused) event.currentTarget.setSelectionRange(0, 0);
    },
    // A finger that scrolls away from the field never reached it.
    onPointerCancel: () => { press.current = "later"; },
    onClick: ({ currentTarget: box }: MouseEvent<HTMLInputElement>) => {
      // A drag has marked its own part.
      marked.current = press.current === "first" && box.selectionStart === box.selectionEnd;
      if (marked.current) box.select();
      press.current = "later";
    },
    onContextMenu: ({ currentTarget: box }: MouseEvent<HTMLInputElement>) => {
      if (press.current === "touch") return;
      marked.current ||= press.current === "first";
      if (marked.current) box.select();
      press.current = "later";
    },
    onInput: () => { marked.current = false; },
    onKeyDownCapture: ({ key }: KeyboardEvent) => { if (/^(Arrow|Home|End)/.test(key)) marked.current = false; },
    onFocus: () => {
      if (!focused) marked.current = press.current !== "touch";
      setFocused(true);
    },
    onBlur: () => {
      // A window that loses the front keeps its field as the active element: the box is not left, and nothing in it is redrawn.
      windowLeft.current = input.current !== null && document.activeElement === input.current;
      if (windowLeft.current) return;
      marked.current = false;
      press.current = "later";
      setFocused(false);
    },
  };
  return { focused, arrival };
}
