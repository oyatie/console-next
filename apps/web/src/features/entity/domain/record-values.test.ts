import { expect, test } from "vitest";
import type { LegalEntity } from "@console/api/pending";
import { placesFrom, repsMode, repsReady } from "./record-values";

test("adding a second representative asks how they represent; the single mode is never carried over", () => {
  const one = { names: ["홍길동"], leaving: [false], added: ["한지원"], mode: "SINGLE" as const };
  expect(repsReady(one, ["홍길동"], "SINGLE")).toBe(false);
  expect(repsReady({ ...one, mode: "SEVERAL" }, ["홍길동"], "SINGLE")).toBe(true);
  expect(repsReady({ names: ["홍길동"], leaving: [true], added: [], mode: null }, ["홍길동"], "SINGLE")).toBe(false);
  expect(repsMode(one)).toBeNull();
  expect(repsMode({ ...one, mode: "JOINT" })).toBe("JOINT");
});

test("people can be placed from the workplace's opening, never before the legal entity's founding or first registration", () => {
  const entity = (incorporated_on: string | null, ...opened: (string | null)[]) =>
    ({ current: { incorporated_on }, registrations: opened.map((opened_on) => ({ current: { opened_on } })) }) as unknown as LegalEntity;
  expect(placesFrom(entity("2020-03-02"), "2021-05-01")).toBe("2021-05-01");
  expect(placesFrom(entity("2020-03-02", "2015-01-01"), "2019-05-01")).toBe("2020-03-02");
  expect(placesFrom(entity(null, "2022-07-01", null, "2020-03-02"), "2019-05-01")).toBe("2020-03-02");
  expect(placesFrom(entity(null, null), "2019-05-01")).toBeNull();
});
