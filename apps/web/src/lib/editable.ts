// SPDX-License-Identifier: LicenseRef-Proprietary
/** Typing goes to text entry; a focused checkbox or row is not text entry. */
export const editable = (el: EventTarget | null) =>
  el instanceof HTMLElement && (el.isContentEditable || /^(TEXTAREA|SELECT)$/.test(el.tagName) || (el instanceof HTMLInputElement && !/^(checkbox|radio|button)$/.test(el.type)));

/** Whether undo there takes back letters of its own: the input a grid keeps ready in its active cell holds none until the cell is open. */
export const holdsLetters = (el: EventTarget | null) => editable(el) && !(el as Element).closest("[role=gridcell]:not([data-editing])");
