/**
 * A ref that focuses its element when it mounts (an editor the user just opened), never again on re-render. A one-line
 * field is selected as a Tab would: what it opens on can be a mask (a phone number), and typing into that kept half of it.
 */
export const focusOnce = (el: HTMLElement | null) => {
  if (el && !el.dataset.focused) {
    el.dataset.focused = "1";
    el.focus();
    if (el instanceof HTMLInputElement) el.select();
  }
};

/** A ref that puts the focus in the first field of a form just opened, or its first input, unless something in the form has it by then. */
export const focusOnOpen = (el: HTMLElement | null) => {
  if (el && !el.closest('[role="dialog"]')?.contains(document.activeElement)) (el.matches("input") ? el : el.querySelector("input"))?.focus();
};

/** As `focusOnOpen`, for a search that was pressed before it was there: with its list open. */
export const openOnOpen = (el: HTMLElement | null) => {
  focusOnOpen(el);
  el?.querySelector("button")?.click();
};
