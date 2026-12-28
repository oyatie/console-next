// SPDX-License-Identifier: LicenseRef-Proprietary
/** A label's words, without the "required" marker after them. */
export function labelText(label: Element) {
  const text = new Range();
  text.selectNodeContents(label);
  const marker = label.querySelector("[data-marker]");
  if (marker) text.setEndBefore(marker);
  return text.toString().trim();
}
