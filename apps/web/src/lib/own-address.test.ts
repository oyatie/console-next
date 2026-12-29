// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { ownAddress } from "./own-address";

test.each([
  ["/payslips", "/payslips"],
  ["/people/person?view=history&day=2027-01-04#report", "/people/person?view=history&day=2027-01-04#report"],
  ["/people?next=https://outside.example/", "/people?next=https://outside.example/"],
  ["/people/../leave", "/leave"],
])("%s stays inside the app", (raw, own) => expect(ownAddress(raw)).toBe(own));

// What a browser would open somewhere else, in every spelling the address parser accepts.
test.each([
  "", "payslips", "https://outside.example/", "//outside.example", "///outside.example", "/\\outside.example", "\\\\outside.example",
  "/\t/outside.example", "/\n/outside.example", "\t//outside.example", " //outside.example", "/.//outside.example", "/people/..//outside.example",
  "/./\\outside.example", "javascript:alert(1)", " javascript:alert(1)", "data:text/html,x", "//user@outside.example/payslips", "/\\\\[",
])("%j never leaves the app", raw => expect(ownAddress(raw)).toBeNull());
