// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, vi } from "vitest";
import { registerThenRecord } from "./use-register";

const { ApiError } = await vi.importActual<typeof import("@console/api")>("@console/api");

// Synthetic numbers: a citizen's and a foreigner's (7th digit 5, with its Mod-11 check digit).
const CITIZEN = "9001011234567", FOREIGNER = "8503155234569";
const detail = { employee: { id: "new-person" } } as never;
const holder = (digits: string) => ({ digits: { current: digits }, halted: { current: undefined as unknown } });

test("the person is created first, with the kind the number names, then the number is recorded for the new id and leaves memory", async () => {
  const number = holder(FOREIGNER);
  const create = vi.fn(async () => {
    expect(number.digits.current).toBe(FOREIGNER);
    return detail;
  });
  const record = vi.fn(async () => ({}));
  expect(await registerThenRecord(number, create, record)).toEqual({ out: detail });
  expect(create).toHaveBeenCalledExactlyOnceWith("ARC");
  expect(record).toHaveBeenCalledExactlyOnceWith("new-person", FOREIGNER);
  expect(create.mock.invocationCallOrder[0]).toBeLessThan(record.mock.invocationCallOrder[0]!);
  expect(number.digits.current).toBe("");
});

test("without a number no kind is sent and nothing is recorded", async () => {
  const create = vi.fn(async () => detail);
  const record = vi.fn(async () => ({}));
  expect(await registerThenRecord(holder(""), create, record)).toEqual({ out: detail });
  expect(create).toHaveBeenCalledExactlyOnceWith(undefined);
  expect(record).not.toHaveBeenCalled();
});

test("a refused registration records nothing and keeps the number for the next try", async () => {
  const number = holder(CITIZEN);
  const refused = new ApiError(409, "duplicate_candidate", "");
  const record = vi.fn(async () => ({}));
  await expect(registerThenRecord(number, async () => { throw refused; }, record)).rejects.toBe(refused);
  expect(record).not.toHaveBeenCalled();
  expect(number.digits.current).toBe(CITIZEN);
});

test.each([
  ["the passkey check is cancelled", new Error("passkey_cancelled")],
  ["the number is another person's", new ApiError(409, "rrn_in_use", "")],
  ["the number is refused", new ApiError(422, "rrn_invalid", "")],
])("when %s the person stays registered and the result names the number that was not recorded", async (_, error) => {
  const number = holder(CITIZEN);
  expect(await registerThenRecord(number, async () => detail, async () => { throw error; })).toEqual({ out: detail, missed: { kind: "RRN", error } });
  expect(number.digits.current).toBe("");
});

test("the digits are taken as they stood when the registration was sent, and the field is cleared once the person exists", async () => {
  const taken = vi.fn();
  const number = { ...holder(CITIZEN), taken };
  const record = vi.fn(async () => ({}));
  await registerThenRecord(number, async () => {
    expect(taken).not.toHaveBeenCalled();
    number.digits.current = FOREIGNER;
    return detail;
  }, record);
  expect(record).toHaveBeenCalledExactlyOnceWith("new-person", CITIZEN);
  expect(taken).toHaveBeenCalledOnce();
  expect(number.digits.current).toBe("");
});

test.each([
  ["the hourly record limit", new ApiError(429, "rrn_record_rate_limited", "")],
  ["a browser without passkeys", new Error("passkey_unavailable")],
])("after %s the run asks for no more passkeys: later numbers are kept unrecorded with the same reason", async (_, error) => {
  const number = holder(CITIZEN);
  const record = vi.fn(async () => { throw error; });
  expect(await registerThenRecord(number, async () => detail, record)).toEqual({ out: detail, missed: { kind: "RRN", error } });
  number.digits.current = FOREIGNER;
  expect(await registerThenRecord(number, async () => detail, record)).toEqual({ out: detail, missed: { kind: "ARC", error } });
  expect(record).toHaveBeenCalledOnce();
});

test("a refusal for one number does not stop the run", async () => {
  const number = holder(CITIZEN);
  const record = vi.fn().mockRejectedValueOnce(new ApiError(409, "rrn_in_use", "")).mockResolvedValueOnce({});
  await registerThenRecord(number, async () => detail, record);
  number.digits.current = FOREIGNER;
  expect(await registerThenRecord(number, async () => detail, record)).toEqual({ out: detail });
  expect(record).toHaveBeenCalledTimes(2);
});
