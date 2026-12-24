import { expect, test } from "vitest";
import { caretAfter, digits, editConcealed } from "./caret";

test("the caret stays after the same digit when separators are inserted", () => {
  // Typing the 4th digit of "1234" shows "123-4": the caret goes after the "4".
  expect(caretAfter("123-4", 4)).toBe(5);
  expect(caretAfter("123-45-67890", 3)).toBe(3);
  expect(caretAfter("123-45-67890", 0)).toBe(0);
  expect(caretAfter("123", 9)).toBe(3);
});

test("full-width digits count", () => {
  expect(digits("１２3-4")).toBe("1234");
});

// A concealed value shows its hidden digits as ●, so the field's text cannot be read back as digits: an edit is taken
// from what changed around the caret, and the hidden digits outside it are kept.
test("an edit to a concealed value keeps the hidden digits outside the edit", () => {
  const all = "9702152123456";
  // Typed or pasted into an empty field, and a whole new number over the old one.
  expect(editConcealed("", "", "970215-2123456", 14, "●")).toBe(all);
  expect(editConcealed(all, "970215-2●●●●●●", "8503141482132", 13, "●")).toBe("8503141482132");
  // A digit typed at the end, and one deleted there.
  expect(editConcealed(all.slice(0, 12), "970215-2●●●●●", "970215-2●●●●●6", 14, "●")).toBe(all);
  expect(editConcealed(all, "970215-2●●●●●●", "970215-2●●●●●", 13, "●")).toBe(all.slice(0, 12));
  // Backspace after the second hidden digit takes that digit, not the last one.
  expect(editConcealed(all, "970215-2●●●●●●", "970215-2●●●●●", 9, "●")).toBe("970215213456");
  // A visible digit replaced in the front part.
  expect(editConcealed(all, "970215-2●●●●●●", "980215-2●●●●●●", 2, "●")).toBe("9802152123456");
  // The separator deleted alone changes no digit.
  expect(editConcealed(all, "970215-2●●●●●●", "9702152●●●●●●", 6, "●")).toBe(all);
});

test("the caret counts hidden digits as digits", () => {
  expect(caretAfter("970215-2●●●●●●", 9, "●")).toBe(10);
});
