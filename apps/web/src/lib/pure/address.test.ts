import { expect, test } from "vitest";
import { manualAddress } from "./address";
import rules from "../../../../../packages/i18n/src/catalogs/import-restricted-headers.json" with { type: "json" };

test("a typed address gives its province and district, or null without a district", () => {
  expect(manualAddress(" 경기  평택시 고덕동 31")).toEqual({ source: "MANUAL_UNVERIFIED", road_addr_part1: "경기 평택시 고덕동 31", si_nm: "경기", sgg_nm: "평택시" });
  expect(manualAddress("경기도 수원시 영통구 광교로 1")?.sgg_nm).toBe("수원시 영통구");
  expect(manualAddress("평택 1공장")).toBeNull();
});

test("a romanized address reads its district the same way", () => {
  expect(manualAddress("Seoul Gangnam-gu Teheran-ro 1")).toEqual({ source: "MANUAL_UNVERIFIED", road_addr_part1: "Seoul Gangnam-gu Teheran-ro 1", si_nm: "Seoul", sgg_nm: "Gangnam-gu" });
  expect(manualAddress("Seoul Teheran-ro 1")).toBeNull();
});

test("a Sejong address names no district: its province stands for it, as the server reads it", () => {
  expect(manualAddress("Sejong-si Hannuri-daero 2130")?.sgg_nm).toBe("Sejong-si");
  const sejong = rules.sejongProvinces[0]!;
  expect(manualAddress(`${sejong} Hannuri-daero 2130`)?.sgg_nm).toBe(sejong);
  expect(manualAddress("Somewhere Hannuri-daero 2130")).toBeNull();
  expect(manualAddress("Sejong-daero 209")).toBeNull();
});
