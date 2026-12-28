// SPDX-License-Identifier: LicenseRef-Proprietary
/** The bank of an account, as it is stored. */
export type Bank = { bank_code: string; bank_name: string };
/** A bank that can be sent: a name and its three digits. */
export const isBank = (bank: Bank | null): bank is Bank => bank !== null && /^\d{3}$/.test(bank.bank_code) && bank.bank_name.trim() !== "";
/** One bank as the list serves it. */
export type BankCode = { code: string; label: string; aliases?: readonly string[]; former?: readonly string[]; other_codes?: readonly string[]; ends_with?: readonly string[] };

const key = (text: string) => text.normalize("NFC").toLowerCase().replace(/[^\p{L}\p{N}]/gu, "");

/**
 * Every bank `text` may mean: none when it is not known, more than one when the person has to choose. The name
 * of a bank that was merged away finds none, as its accounts may have moved. The same answers as
 * the server's `bank::find` (backend/crates/refdata/domain/src/bank.rs), on the list already read.
 */
export function findBanks<B extends BankCode>(list: readonly B[], text: string): B[] {
  const wanted = key(text);
  if (!wanted) return [];
  const named = list.filter((bank) => [bank.label, ...(bank.aliases ?? [])].some((name) => key(name) === wanted));
  return named.length > 0 ? named : list.filter((bank) => bank.ends_with?.some((end) => wanted.endsWith(end)));
}

/** The bank to offer for a `code` that is on no list, as banks were merged: never taken by itself, an account may have moved. */
export const bankFor = <B extends BankCode>(list: readonly B[], code: string | null | undefined): B | undefined =>
  list.find((bank) => bank.other_codes?.includes(code ?? ""));
