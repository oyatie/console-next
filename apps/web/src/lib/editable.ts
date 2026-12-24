// SPDX-License-Identifier: LicenseRef-Proprietary
/** Typing goes to text entry; a focused checkbox or row is not text entry. */
export const editable = (el: EventTarget | null) =>
  el instanceof HTMLElement && (el.isContentEditable || /^(TEXTAREA|SELECT)$/.test(el.tagName) || (el instanceof HTMLInputElement && !/^(checkbox|radio|button)$/.test(el.type)));
