// SPDX-License-Identifier: LicenseRef-Proprietary
/**
 * What a salary account write's passkey is bound to: the operation and the person. An entry adds its bank code and
 * the number's last four digits as the server reads them, never the number: a digest of it could be brute-forced.
 */
export const bankAccountBinding = (
  employeeId: string,
  operation: "CONFIRM" | "REPORT" | { bank_code: string; account_number: string },
) =>
  `BANK_ACCOUNT:${
    typeof operation === "string"
      ? operation
      : `RECORD:${operation.bank_code.trim()}:${operation.account_number.normalize("NFKC").replace(/\D/g, "").slice(-4)}`
  }:${employeeId}`;
