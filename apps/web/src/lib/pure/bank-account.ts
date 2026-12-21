// SPDX-License-Identifier: LicenseRef-Proprietary
/** A salary account without its number: the bank and the last four digits, as every screen shows it. */
export const maskedAccount = (bankName: string, last4: string) => `${bankName} ••••${last4}`;
