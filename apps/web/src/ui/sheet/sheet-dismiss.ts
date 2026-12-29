// SPDX-License-Identifier: LicenseRef-Proprietary
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type FormEvent } from "react";
import { editable } from "../../lib/editable";
import { isImeKey } from "../../lib/pure/ime";
import { popupOpen } from "../../lib/pure/popup";
import { useBackBlock } from "../../lib/react/navigation-block";

const FORM_CONTROL = "form, .form, input, select, textarea, [contenteditable=true], [data-form-value]";
const VALUE_CONTROL = 'input:not([type="search"]):not([type="file"]):not([role="searchbox"]):not([role="combobox"]), select, textarea, [contenteditable="true"], [data-form-value]';
type OpeningValues = { values: Map<string, string>; anonymous: WeakMap<Element, string>; next: number };

function controlValue(control: Element) {
  const committed = control.getAttribute("data-form-value");
  if (committed !== null) return committed;
  if (control instanceof HTMLInputElement)
    return control.type === "checkbox" || control.type === "radio" ? `${control.checked}:${control.value}` : control.value;
  if (control instanceof HTMLSelectElement)
    return control.multiple ? JSON.stringify([...control.selectedOptions].map(option => option.value)) : control.value;
  if (control instanceof HTMLTextAreaElement) return control.value;
  return control.getAttribute("contenteditable") === "true" ? (control.textContent ?? "") : "";
}

function readValues(root: Element, opening: OpeningValues) {
  const repeated = new Map<string, number>();
  const parts: string[] = [];
  let dirty = false;
  for (const control of root.querySelectorAll(VALUE_CONTROL)) {
    const name = control.getAttribute("name");
    const labelled = control.getAttribute("aria-label") ?? control.querySelector("label")?.textContent?.replace(/\*\s*$/, "").trim();
    const input = control instanceof HTMLInputElement ? `:${control.type}:${control.type === "checkbox" || control.type === "radio" ? control.value : ""}` : "";
    const identity = labelled && control.hasAttribute("data-form-value")
      ? `form:${labelled}`
      : control.id ? `id:${control.id}` : name ? `name:${control.tagName}:${name}${input}` : labelled ? `aria:${control.tagName}:${labelled}` : null;
    let key = identity;
    if (identity) {
      const occurrence = repeated.get(identity) ?? 0;
      repeated.set(identity, occurrence + 1);
      key = `${identity}:${occurrence}`;
    } else {
      key = opening.anonymous.get(control) ?? `anonymous:${opening.next++}`;
      opening.anonymous.set(control, key);
    }
    const value = controlValue(control);
    parts.push(`${key}=${value}`);
    if (!opening.values.has(key)) opening.values.set(key, value);
    else if (opening.values.get(key) !== value) dirty = true;
  }
  return { dirty, snapshot: parts.join("\n") };
}

const swallow = (event: Event) => {
  event.preventDefault();
  event.stopPropagation();
};

const MODIFIERS = new Set(["Alt", "Control", "Meta", "Shift"]);
/** A key that goes on with the form. The way out pressed again, a shortcut and the search are ways to leave, not typing on. */
const typesOn = (event: KeyboardEvent, target: HTMLElement) =>
  !((event.key === "Enter" || event.key === " ") && target.closest?.("button, a"))
  && !(event.altKey || event.ctrlKey || event.metaKey || MODIFIERS.has(event.key))
  && (event.key !== "/" || editable(target));

/**
 * One dismissal contract for modal and docked sheets. `page`: the form is a page of its own, so the links around it are held
 * while it is unsaved, and Escape neither leaves nor asks. `held`: a way out was pressed while a send is pending.
 */
export function useSheetDismiss<E extends HTMLElement>({ onClose, pending, dirty: dirtyProp, nativeEscape, page }: { onClose: () => void; pending?: boolean; dirty?: boolean; nativeEscape?: boolean; page?: boolean }) {
  const ref = useRef<E>(null);
  const controlled = dirtyProp !== undefined;
  const [changed, setChanged] = useState(false);
  const opening = useRef<OpeningValues>({ values: new Map(), anonymous: new WeakMap(), next: 0 });
  const lastSnapshot = useRef<string | null>(null);
  const [armed, setArmedState] = useState(false);
  const armedRef = useRef(false);
  // Whether the clicks under way, a double click or more, are the ones that raised the warning.
  const raisedNow = useRef(false);
  const [held, setHeld] = useState(false);
  if (held && !pending) setHeld(false);
  const dirty = controlled ? Boolean(dirtyProp) : changed;
  const arm = useCallback(() => {
    armedRef.current = true;
    raisedNow.current = true;
    setArmedState(true);
  }, []);
  const disarm = useCallback(() => {
    armedRef.current = false;
    setArmedState(false);
  }, []);
  const isTop = useCallback(() => {
    const layers = document.querySelectorAll("[data-sheet-layer]");
    return layers.length === 0 || layers.item(layers.length - 1) === ref.current;
  }, []);
  const requestClose = useCallback(() => {
    if (pending || !isTop()) return;
    if (dirty && !armedRef.current) return arm();
    disarm();
    onClose();
  }, [pending, onClose, dirty, isTop, arm, disarm]);
  const refresh = useCallback(() => {
    if (controlled || !ref.current) return;
    const { dirty: next, snapshot } = readValues(ref.current, opening.current);
    if (lastSnapshot.current !== null && lastSnapshot.current !== snapshot && armedRef.current) disarm();
    lastSnapshot.current = snapshot;
    setChanged(current => current === next ? current : next);
  }, [controlled, disarm]);
  useLayoutEffect(refresh);
  useEffect(() => {
    const layer = ref.current;
    if (controlled || !layer) return;
    refresh();
    const observer = new MutationObserver(() => refresh());
    observer.observe(layer, { childList: true, subtree: true, attributes: true, attributeFilter: ["data-form-value"] });
    return () => observer.disconnect();
  }, [controlled, refresh]);
  const note = () => {
    refresh();
    disarm();
  };
  // Both run together with the field's own handler. Never `onInputCapture`, which runs before it: the sheet would draw in
  // between and put a field held in state back to its old value, and what was typed is gone. For the same reason a
  // select's `input`, sent ahead of the `change` its field hears, is left to that one.
  const edits = {
    onChangeCapture: note,
    onInput: (event: FormEvent) => {
      if (!(event.target instanceof HTMLSelectElement)) note();
    },
  };
  const onBackdrop = () => {
    if (pending || !isTop()) return;
    if (controlled || dirty || ref.current?.querySelector(FORM_CONTROL)) {
      if (dirty) arm();
      return;
    }
    requestClose();
  };

  // With the draw that gives the close button back, not after it: an Escape in between would be one of the sending.
  useLayoutEffect(() => {
    const layer = ref.current;
    if (!layer) return;
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement;
      if (event.key !== "Escape") return void (armedRef.current && typesOn(event, target) && disarm());
      const ownDialog = layer.matches('[role="dialog"]') ? layer : layer.querySelector('[role="dialog"]');
      const targetDialog = target.closest?.('[role="dialog"]');
      if (page || event.defaultPrevented || isImeKey(event) || target.closest?.('[role="listbox"]') || popupOpen(target)
        || (targetDialog && targetDialog !== ownDialog) || !isTop()) return;
      if (pending) return;
      if (dirty && !armedRef.current) {
        swallow(event);
        arm();
      } else if (nativeEscape) {
        swallow(event);
        requestClose();
      }
    };
    layer.addEventListener("keydown", onKeyDown);
    return () => layer.removeEventListener("keydown", onKeyDown);
  }, [isTop, requestClose, disarm, pending, dirty, nativeEscape, page, arm]);

  // Sending is going on with the form: what the server says next is not hidden behind the warning.
  if (armed && pending) setArmedState(false);
  useEffect(() => {
    if (pending) armedRef.current = false;
  }, [pending]);

  // Nothing in the form takes the focus while it is sent, so the browser drops it, and the next Escape would reach no sheet.
  // One that stays open takes it back; a page that moves the focus itself still does.
  const sending = useRef(false);
  useLayoutEffect(() => {
    if (sending.current && !pending && !page && isTop() && document.activeElement === document.body)
      ref.current?.querySelector<HTMLElement>('[role="dialog"], h2')?.focus({ preventScroll: true });
    sending.current = Boolean(pending);
  }, [pending, page, isTop]);

  // The press that raised the warning lasts while its key is held, wherever the focus went, and a double click is one
  // press too: neither is the second one.
  useEffect(() => {
    const onFirstPress = (event: MouseEvent) => {
      if (event.detail < 2) raisedNow.current = false;
    };
    const onDoubleClick = (event: MouseEvent) => {
      if (event.detail > 1 && armedRef.current && raisedNow.current) swallow(event);
    };
    const onHeldKey = (event: KeyboardEvent) => {
      if (event.repeat && armedRef.current && (event.key === "Enter" || event.key === "Escape" || event.altKey || event.metaKey)) swallow(event);
    };
    document.addEventListener("keydown", onHeldKey, true);
    // Ahead of whatever holds the page's links, which listens on the document.
    window.addEventListener("mousedown", onFirstPress, true);
    window.addEventListener("click", onDoubleClick, true);
    return () => {
      document.removeEventListener("keydown", onHeldKey, true);
      window.removeEventListener("mousedown", onFirstPress, true);
      window.removeEventListener("click", onDoubleClick, true);
    };
  }, []);

  const guarded = Boolean(pending || (dirty && !armed));
  const blockBack = useCallback(() => {
    if (!isTop()) return false;
    if (pending) {
      setHeld(true);
      return true;
    }
    if (dirty && !armedRef.current) {
      arm();
      return true;
    }
    return false;
  }, [isTop, pending, dirty, arm]);
  // A link in the form leaves it as Back does. A new tab, a download and another view of the same page keep it, and what
  // became of a request (`data-never-held`) is the way to finish it.
  useEffect(() => {
    const layer = ref.current;
    if (!layer) return;
    const onLink = (event: MouseEvent) => {
      const link = (event.target as Element).closest<HTMLAnchorElement>("a[href]:not([target=_blank], [download], [data-never-held])");
      const leaves = link && link.origin === location.origin && link.pathname !== location.pathname && !(event.altKey || event.ctrlKey || event.metaKey || event.shiftKey);
      if (leaves && blockBack()) swallow(event);
    };
    layer.addEventListener("click", onLink, true);
    return () => layer.removeEventListener("click", onLink, true);
  }, [blockBack]);
  const shouldCloseOnPop = useCallback(() => !pending && isTop(), [pending, isTop]);
  const closeAfterPop = useCallback(() => {
    if (!ref.current?.isConnected) return;
    disarm();
    onClose();
  }, [disarm, onClose]);
  useBackBlock(guarded, dirty, blockBack, shouldCloseOnPop, closeAfterPop, page);

  return { ref, dirty, armed, held, requestClose, edits, onBackdrop };
}
