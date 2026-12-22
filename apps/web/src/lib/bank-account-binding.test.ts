// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { bankAccountBinding } from "./bank-account-binding";

test("an entry binds its bank and the last four digits as the server reads them, the others only the operation", () => {
  expect(bankAccountBinding("emp-1", { bank_code: " 088 ", account_number: "110-２３４-５６７８９" })).toBe("BANK_ACCOUNT:RECORD:088:6789:emp-1");
  expect(bankAccountBinding("emp-1", "CONFIRM")).toBe("BANK_ACCOUNT:CONFIRM:emp-1");
  expect(bankAccountBinding("emp-1", "REPORT")).toBe("BANK_ACCOUNT:REPORT:emp-1");
});
