// SPDX-License-Identifier: LicenseRef-Proprietary
import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { findBanks, type BankCode } from "./find";

const { codes, examples } = JSON.parse(readFileSync(new URL("../../../../../backend/crates/refdata/lists/data/bank-2026-12-28.json", import.meta.url), "utf8")) as {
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
