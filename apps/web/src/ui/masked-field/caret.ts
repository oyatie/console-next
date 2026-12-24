/** ASCII digits of `s`; full-width digits count. */
export const digits = (s: string) => s.replace(/[０-９]/g, (c) => String.fromCharCode(c.charCodeAt(0) - 0xfee0)).replace(/\D/g, "");

/** How many digits `s` holds, a hidden digit (`mark`) counted. */
export const slots = (s: string, mark = "") => digits(mark ? s.replaceAll(mark, "0") : s).length;

/**
 * Where the caret goes after reformatting: right after the same count of digits that preceded it in the
 * raw input, so typing or deleting mid-value never throws the caret to the end. A hidden digit (`mark`) counts.
 */
export function caretAfter(formatted: string, digitsBefore: number, mark = "") {
  if (digitsBefore <= 0) return 0;
  let seen = 0;
  for (let i = 0; i < formatted.length; i++) if ((/\d/.test(formatted[i]!) || formatted[i] === mark) && ++seen === digitsBefore) return i + 1;
  return formatted.length;
}

/** The shown value with every digit from the `from`th on hidden as `mark`. */
export const hideFrom = (shown: string, from: number, mark: string) => {
  let seen = 0;
  return shown.replace(/\d/g, (d) => (seen++ < from ? d : mark));
};

/**
 * The digits after an edit to a field showing `shown` (hidden digits as `mark`) for `value`. The text cannot be read back,
 * so the edit is what changed around the caret: what follows the caret is the old text's end, what precedes it the
 * old text's start as far as both agree, and the digits typed between replace what was there.
 */
export function editConcealed(value: string, shown: string, raw: string, caret: number, mark: string) {
  const tail = Math.min(raw.length - caret, shown.length);
  const limit = Math.min(caret, shown.length - tail);
  let head = 0;
  while (head < limit && raw[head] === shown[head]) head++;
  const kept = slots(shown.slice(0, head), mark);
  const keptTail = slots(shown.slice(shown.length - tail), mark);
  return value.slice(0, kept) + digits(raw.slice(head, caret)) + value.slice(value.length - keptTail);
}
