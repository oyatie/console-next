// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { bankFor, findBanks, type BankCode } from "./find";

const { codes, examples } = JSON.parse(readFileSync(new URL("../../../../../../backend/crates/refdata/domain/data/bank-2026-12-28.json", import.meta.url), "utf8")) as {
  codes: BankCode[];
  examples: { names: { text: string; codes: string[] }[] };
};

test("what people write finds the bank, or asks which one, as the server does", () => {
  expect(examples.names.length).toBeGreaterThan(20);
  expect(examples.names.map(({ text }) => ({ text, codes: findBanks(codes, text).map((bank) => bank.code) }))).toEqual(examples.names);
});

test("a name written in separate letters is the same name", () => {
  expect(findBanks([{ code: "088", label: "Café Bank" }], "Café Bank".normalize("NFD"))).toHaveLength(1);
});

test("the code of a bank merged away offers the bank that took it over, and any other code none", () => {
  expect(["005", "010", "021", "026", "088", "301", null].map((code) => bankFor(codes, code)?.code)).toEqual(["081", "011", "088", "088", undefined, undefined, undefined]);
});
