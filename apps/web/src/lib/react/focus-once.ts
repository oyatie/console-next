/** A ref that focuses its element when it mounts (an editor the user just opened), never again on re-render. */
export const focusOnce = (el: HTMLElement | null) => {
  if (el && !el.dataset.focused) {
    el.dataset.focused = "1";
    el.focus();
  }
};

/** A ref that puts the focus in the first field of a form just opened, or its first input, unless something in the form has it by then. */
export const focusOnOpen = (el: HTMLElement | null) => {
  if (el && !el.closest('[role="dialog"]')?.contains(document.activeElement)) (el.matches("input") ? el : el.querySelector("input"))?.focus();
};
