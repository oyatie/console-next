import { expect, test } from "vitest";
import { listPosition, maskedBirth, maskedDigits, maskedPhone, registerGaps, registerItems, serviceSpan } from "./card";

test("default masks show only what identifies the field, never the value", () => {
  expect(maskedBirth()).toBe("••••-••-••");
  expect(maskedPhone("+821012345821")).toBe("010-••••-5821");
  expect(maskedPhone("010-1234-5821")).toBe("010-••••-5821");
  expect(maskedPhone("123")).toBe("••••");
});

test("register items: 경력 없음 counts as recorded, 해고·퇴직 is n/a while employed, 기타 is never a gap", () => {
  const base = { name: "윤하준", sex: "MALE", birth: "1994-08-21", address: null, careers: [], job: null, hireDate: "2019-03-14", exited: false, exitReason: null };
  const items = registerItems(base);
  expect(items.map((i) => i.present)).toEqual([true, true, true, false, true, false, true, true, true]);
  expect(registerGaps(items)).toBe(2);
  expect(registerGaps(registerItems({ ...base, careers: null, exited: true }))).toBe(4);
});

test("service span counts whole months, nothing before the hire date", () => {
  expect(serviceSpan("2019-03-14", "2026-10-06")).toEqual({ years: 7, months: 6 });
  expect(serviceSpan("2019-03-14", "2026-03-13")).toEqual({ years: 6, months: 11 });
  expect(serviceSpan("2026-11-02", "2026-10-06")).toBeNull();
});

test("list position walks the unit's list", () => {
  expect(listPosition(["a", "b", "c"], "b")).toEqual({ index: 2, total: 3, prev: "a", next: "c" });
  expect(listPosition(["a"], "z")).toBeNull();
});

test("a number's mask reads as its widest digits; any other mask has none", () => {
  expect(maskedDigits("••••••-•••••••")).toBe("000000-0000000");
  expect(maskedDigits(maskedBirth())).toBe("0000-00-00");
  expect(maskedDigits("010-••••-1234")).toBe("010-0000-1234");
  expect(maskedDigits("withheld")).toBeNull();
  expect(maskedDigits("••••")).toBeNull();
  expect(maskedDigits("Gangnam-gu ••")).toBeNull();
});
