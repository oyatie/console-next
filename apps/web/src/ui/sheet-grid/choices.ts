// SPDX-License-Identifier: LicenseRef-Proprietary
// The options a choice column edits through, narrowed by what is typed, and the one Enter saves. Pure.

const fold = (s: string) => s.replace(/\s/g, "").toLowerCase();

/** The options the typed text narrows to (all of them for nothing typed); spaces and case never count. */
export function narrow(words: readonly string[], text: string): readonly string[] {
  const q = fold(text);
  return words.filter((w) => !q || fold(w).includes(q));
}

/**
 * Which narrowed option Enter saves: the one picked (arrows or a click), else the one the text is, case and spaces
 * aside; a listed column, which takes nothing but its options, falls back to the first. Null: the text as typed.
 */
export function highlighted(options: readonly string[], text: string, picked: number | null, listed?: boolean): number | null {
  if (picked !== null && options.length) return Math.min(picked, options.length - 1);
  const exact = options.findIndex((o) => fold(o) === fold(text));
  return exact >= 0 ? exact : listed && fold(text) && options.length ? 0 : null;
}

/** The index of the option a cell holds, or null when what it holds is not one of them. */
export const heldOption = (words: readonly string[], value: string) => (words.includes(value) ? words.indexOf(value) : null);
